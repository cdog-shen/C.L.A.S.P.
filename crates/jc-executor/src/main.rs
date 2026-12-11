use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use jc_executor::{
    config::executor::GLOBAL_CONFIG,
    infra,
    service::python_task::{self},
};
use serde_json::json;
use share_lib::{jc_protocol::*, logger};
use tokio::io::{AsyncRead, AsyncWrite};

#[derive(Debug)]
struct Args {
    endpoint: String,
    generation: u64,
    interpreter: String,
    script_root: Option<PathBuf>,
    config: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut endpoint = None;
    let mut generation = None;
    let mut interpreter = None;
    let mut script_root = None;
    let mut config = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {arg}"))?;
        match arg.as_str() {
            "--endpoint" => endpoint = Some(value),
            "--generation" => {
                generation = Some(
                    value
                        .parse::<u64>()
                        .map_err(|error| format!("invalid generation: {error}"))?,
                );
            }
            "--interpreter" => interpreter = Some(value),
            "--script-root" => script_root = Some(PathBuf::from(value)),
            "--config" => config = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    Ok(Args {
        endpoint: endpoint.ok_or_else(|| "--endpoint is required".to_owned())?,
        generation: generation.ok_or_else(|| "--generation is required".to_owned())?,
        interpreter: interpreter.ok_or_else(|| "--interpreter is required".to_owned())?,
        script_root,
        config,
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let reload_result = if let Some(path) = &args.config {
        std::fs::File::open(path)
            .map_err(|error| format!("unable to open {}: {error}", path.display()))
            .and_then(|mut file| {
                GLOBAL_CONFIG
                    .lock()
                    .unwrap()
                    .reload_from(&mut file)
                    .map_err(|error| format!("{error:?}"))
            })
    } else {
        GLOBAL_CONFIG
            .lock()
            .unwrap()
            .reload()
            .map_err(|error| format!("{error:?}"))
    };
    if let Err(error) = reload_result {
        eprintln!("unable to load executor config: {error}");
        return ExitCode::FAILURE;
    }
    let (log_path, log_level, configured_script_root, max_frame_bytes) = {
        let config = GLOBAL_CONFIG.lock().unwrap();
        (
            config.log_path.clone(),
            config.log_level.clone(),
            config.script_dir.clone(),
            config.max_frame_bytes,
        )
    };
    logger::init_logger(&log_path, &log_level);
    let script_root = args
        .script_root
        .clone()
        .unwrap_or_else(|| PathBuf::from(configured_script_root));

    match run(args, script_root, max_frame_bytes).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("Executor stopped: {error}");
            eprintln!("Executor stopped: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args, script_root: PathBuf, max_frame_bytes: usize) -> Result<(), String> {
    let ready = python_task::initialize_python(&script_root, args.generation, &args.interpreter)?;
    let mut stream = infra::connect(&args.endpoint)
        .await
        .map_err(|error| format!("unable to connect to worker: {error}"))?;
    let ready = JsonRpcRequest::notification(METHOD_EXECUTOR_READY, &ready)
        .map_err(|error| error.to_string())?;
    write_json_frame(&mut stream, &ready)
        .await
        .map_err(|error| error.to_string())?;
    run_loop(
        &mut stream,
        &script_root,
        max_frame_bytes,
        args.generation,
        &args.interpreter,
    )
    .await
}

async fn run_loop<S>(
    stream: &mut S,
    script_root: &Path,
    max_frame_bytes: usize,
    generation: u64,
    interpreter: &str,
) -> Result<(), String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut completed_tasks = 0_u64;
    loop {
        let request = match read_json_frame::<_, JsonRpcRequest>(stream, max_frame_bytes).await {
            Ok(request) => request,
            Err(FrameError::Json(error)) => {
                let response = JsonRpcResponse::error(
                    None,
                    JsonRpcError::new(PARSE_ERROR, "parse error", Some(error.to_string())),
                );
                write_json_frame(stream, &response)
                    .await
                    .map_err(|error| error.to_string())?;
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        if let Err(error) = request.validate() {
            write_json_frame(stream, &JsonRpcResponse::error(request.id.clone(), error))
                .await
                .map_err(|error| error.to_string())?;
            continue;
        }

        match request.method.as_str() {
            METHOD_TASK_EXECUTE => {
                let id = request.id.clone();
                let response = match (id.clone(), request.params::<TaskExecuteParams>()) {
                    (Some(id), Ok(params)) if params.executor_generation == Some(generation) => {
                        completed_tasks += 1;
                        let result = python_task::execute(&params, script_root, generation);
                        JsonRpcResponse::success(id, &result).map_err(|error| error.to_string())?
                    }
                    (Some(id), Ok(_)) => JsonRpcResponse::error(
                        Some(id),
                        JsonRpcError::new(
                            GENERATION_MISMATCH,
                            "executor generation mismatch",
                            None,
                        ),
                    ),
                    (Some(id), Err(error)) => JsonRpcResponse::error(Some(id), error),
                    (None, _) => {
                        continue;
                    }
                };
                write_json_frame(stream, &response)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            METHOD_EXECUTOR_PING => {
                let Some(id) = request.id.clone() else {
                    continue;
                };
                let response = JsonRpcResponse::success(
                    id,
                    &ExecutorPingResult {
                        generation,
                        interpreter: interpreter.to_owned(),
                        completed_tasks,
                    },
                )
                .map_err(|error| error.to_string())?;
                write_json_frame(stream, &response)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            METHOD_EXECUTOR_SHUTDOWN => {
                if let Some(id) = request.id.clone() {
                    let response = JsonRpcResponse::success(id, &json!({"stopping": true}))
                        .map_err(|error| error.to_string())?;
                    write_json_frame(stream, &response)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                return Ok(());
            }
            _ => {
                if request.id.is_some() {
                    let response = JsonRpcResponse::error(
                        request.id.clone(),
                        JsonRpcError::new(METHOD_NOT_FOUND, "method not found", None),
                    );
                    write_json_frame(stream, &response)
                        .await
                        .map_err(|error| error.to_string())?;
                }
            }
        }
    }
}
