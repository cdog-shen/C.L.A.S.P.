use std::{mem::size_of, process::Stdio, ptr::null, time::Duration};

use share_lib::jc_protocol::ExecutorReadyParams;
use tokio::{
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    process::{Child, Command},
    time::timeout,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
        Threading::{CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
    },
};

use super::{command_environment, read_ready, spawn_log_tasks};
use crate::config::worker::{AllConfigs, InterpreterConfig};

struct JobHandle(HANDLE);

unsafe impl Send for JobHandle {}

impl Drop for JobHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub struct RunningExecutor {
    pub child: Child,
    pub stream: NamedPipeServer,
    pub ready: ExecutorReadyParams,
    endpoint: String,
    job: JobHandle,
}

impl RunningExecutor {
    pub fn endpoint(&self) -> String {
        self.endpoint.clone()
    }

    pub async fn terminate(&mut self, timeout_ms: u64) {
        if !self.job.0.is_null() {
            unsafe {
                TerminateJobObject(self.job.0, 1);
            }
        } else {
            let _ = self.child.start_kill();
        }
        let _ = timeout(Duration::from_millis(timeout_ms), self.child.wait()).await;
    }
}

fn resume_primary_thread(process_id: u32) -> Result<(), String> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err("unable to enumerate executor threads".to_owned());
    }
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    let mut found = None;
    if unsafe { Thread32First(snapshot, &mut entry) } != 0 {
        loop {
            if entry.th32OwnerProcessID == process_id {
                found = Some(entry.th32ThreadID);
                break;
            }
            if unsafe { Thread32Next(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe {
        CloseHandle(snapshot);
    }
    let thread_id = found.ok_or_else(|| "executor primary thread was not found".to_owned())?;
    let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, thread_id) };
    if thread.is_null() {
        return Err("unable to open executor primary thread".to_owned());
    }
    let result = unsafe { ResumeThread(thread) };
    unsafe {
        CloseHandle(thread);
    }
    if result == u32::MAX {
        return Err("unable to resume executor primary thread".to_owned());
    }
    Ok(())
}

pub async fn spawn(
    config: &AllConfigs,
    interpreter: &str,
    profile: &InterpreterConfig,
    generation: u64,
) -> Result<RunningExecutor, String> {
    let endpoint = format!(
        r"\\.\pipe\{}-{}-{}-{}",
        config.mq_queue_prefix, config.node_id, interpreter, generation
    );
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&endpoint)
        .map_err(|error| format!("unable to create named pipe: {error}"))?;
    let job = JobHandle(unsafe { CreateJobObjectW(null(), null()) });
    if job.0.is_null() {
        return Err("unable to create Windows Job Object".to_owned());
    }
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if configured == 0 {
        return Err("unable to configure Windows Job Object".to_owned());
    }
    let executor = profile.executor_path(&config.executor_path);
    let mut command = Command::new(&executor);
    command
        .arg("--endpoint")
        .arg(&endpoint)
        .arg("--generation")
        .arg(generation.to_string())
        .arg("--interpreter")
        .arg(interpreter)
        .arg("--script-root")
        .arg(&config.script_dir)
        .arg("--config")
        .arg(&config.executor_config)
        .creation_flags(CREATE_SUSPENDED)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command_environment(&mut command, profile);
    let mut child = command
        .spawn()
        .map_err(|error| format!("unable to spawn {}: {error}", executor.display()))?;
    spawn_log_tasks(
        &mut child,
        format!("{}/{}/{}", config.node_id, interpreter, generation),
    );
    let process = child
        .raw_handle()
        .ok_or_else(|| "executor process handle is unavailable".to_owned())?
        as HANDLE;
    if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
        let _ = child.start_kill();
        return Err("unable to assign executor to Windows Job Object".to_owned());
    }
    if let Err(error) = resume_primary_thread(child.id().unwrap_or_default()) {
        unsafe {
            TerminateJobObject(job.0, 1);
        }
        return Err(error);
    }
    let mut stream = timeout(
        Duration::from_millis(config.executor_startup_timeout_ms),
        server.connect(),
    )
    .await
    .map_err(|_| "executor named pipe connect timed out".to_owned())?
    .map_err(|error| error.to_string())?;
    let mut process = RunningExecutor {
        child,
        stream,
        ready: ExecutorReadyParams {
            generation,
            interpreter: interpreter.to_owned(),
            python_version: String::new(),
            executable: String::new(),
            prefix: String::new(),
            base_prefix: String::new(),
        },
        endpoint: endpoint.clone(),
        job,
    };
    match read_ready(
        &mut process.stream,
        config,
        interpreter,
        profile,
        generation,
    )
    .await
    {
        Ok(ready) => {
            process.ready = ready;
            Ok(process)
        }
        Err(error) => {
            process.terminate(config.executor_shutdown_timeout_ms).await;
            Err(error)
        }
    }
}
