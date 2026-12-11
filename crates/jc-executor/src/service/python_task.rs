use std::{
    ffi::CString,
    fs,
    path::{Path, PathBuf},
};

use pyo3::{
    PyErr, Python,
    prelude::*,
    types::{PyDict, PyDictMethods, PyList, PyListMethods, PyModule},
};
use serde_json::Value;
use share_lib::jc_protocol::{
    ExecutorReadyParams, RunOutcome, TaskErrorDetail, TaskExecuteParams, TaskResultData,
};

#[derive(Debug, Clone)]
pub struct PythonEnvironmentInfo {
    pub python_version: String,
    pub executable: String,
    pub prefix: String,
    pub base_prefix: String,
}

#[derive(Debug)]
struct ExecutionFailure {
    outcome: RunOutcome,
    kind: String,
    message: String,
    traceback: Option<String>,
}

impl ExecutionFailure {
    fn executor(message: impl Into<String>) -> Self {
        Self {
            outcome: RunOutcome::ExecutorError,
            kind: "executor_error".to_owned(),
            message: message.into(),
            traceback: None,
        }
    }

    fn python(py: Python<'_>, error: PyErr) -> Self {
        let traceback = format_python_traceback(py, &error);
        Self {
            outcome: RunOutcome::PythonException,
            kind: error
                .get_type(py)
                .name()
                .map(|name| name.to_string())
                .unwrap_or_else(|_| "PythonException".to_owned()),
            message: error.value(py).to_string(),
            traceback,
        }
    }
}

pub fn resolve_script_path(root: &Path, script: &str) -> Result<PathBuf, String> {
    let dotted = script.contains('.');
    let separator = if dotted { '.' } else { '_' };
    let parts = script.split(separator).collect::<Vec<_>>();
    if parts.len() < (if dotted { 2 } else { 1 })
        || parts.iter().any(|part| {
            part.is_empty()
                || !part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || (dotted && ch == '_'))
        })
    {
        return Err(format!("invalid script name: {script}"));
    }

    let root = root
        .canonicalize()
        .map_err(|error| format!("unable to resolve script root {}: {error}", root.display()))?;
    let mut path = root.clone();
    for part in &parts[..parts.len() - 1] {
        path.push(part);
    }
    let file_name = if dotted {
        parts[parts.len() - 1]
    } else {
        script
    };
    path.push(format!("{file_name}.py"));
    let path = path
        .canonicalize()
        .map_err(|error| format!("unable to resolve script {script}: {error}"))?;
    if !path.starts_with(&root) {
        return Err(format!(
            "script {script} escapes the configured script root"
        ));
    }
    Ok(path)
}

pub fn initialize_python(
    script_root: &Path,
    generation: u64,
    interpreter: &str,
) -> Result<ExecutorReadyParams, String> {
    log::info!(
        "Initializing CPython: PYTHONEXECUTABLE={:?}, VIRTUAL_ENV={:?}",
        std::env::var("PYTHONEXECUTABLE"),
        std::env::var("VIRTUAL_ENV")
    );
    Python::initialize();
    Python::attach(|py| -> Result<ExecutorReadyParams, String> {
        let root = script_root
            .canonicalize()
            .map_err(|error| format!("unable to resolve script root: {error}"))?;
        let sys = PyModule::import(py, "sys").map_err(|error| error.to_string())?;
        let path = sys
            .getattr("path")
            .map_err(|error| error.to_string())?
            .cast_into::<PyList>()
            .map_err(|error| error.to_string())?;
        path.insert(0, root.to_string_lossy().as_ref())
            .map_err(|error| error.to_string())?;

        let environment = PythonEnvironmentInfo {
            python_version: sys
                .getattr("version")
                .and_then(|value| value.extract::<String>())
                .map_err(|error| error.to_string())?,
            executable: sys
                .getattr("executable")
                .and_then(|value| value.extract::<String>())
                .map_err(|error| error.to_string())?,
            prefix: sys
                .getattr("prefix")
                .and_then(|value| value.extract::<String>())
                .map_err(|error| error.to_string())?,
            base_prefix: sys
                .getattr("base_prefix")
                .and_then(|value| value.extract::<String>())
                .map_err(|error| error.to_string())?,
        };
        validate_environment(&environment, &path)?;
        PyModule::import(py, "util")
            .map_err(|error| format!("unable to import shared script util package: {error}"))?;

        Ok(ExecutorReadyParams {
            generation,
            interpreter: interpreter.to_owned(),
            python_version: environment.python_version,
            executable: environment.executable,
            prefix: environment.prefix,
            base_prefix: environment.base_prefix,
        })
    })
}

fn validate_environment(
    environment: &PythonEnvironmentInfo,
    path: &Bound<'_, PyList>,
) -> Result<(), String> {
    if let Ok(expected) = std::env::var("PYTHONEXECUTABLE")
        && !paths_equal(Path::new(&environment.executable), Path::new(&expected))
    {
        return Err(format!(
            "CPython ignored PYTHONEXECUTABLE: expected {expected}, got {}",
            environment.executable
        ));
    }
    if let Ok(expected) = std::env::var("VIRTUAL_ENV") {
        if !paths_equal(Path::new(&environment.prefix), Path::new(&expected)) {
            return Err(format!(
                "CPython did not select the requested venv: expected prefix {expected}, got {}",
                environment.prefix
            ));
        }
        let root = Path::new(&expected);
        let has_venv_site_packages = path
            .iter()
            .filter_map(|entry| entry.extract::<String>().ok())
            .any(|entry| {
                let candidate = Path::new(&entry);
                candidate.starts_with(root)
                    && entry
                        .rsplit(['/', '\\'])
                        .next()
                        .is_some_and(|part| part == "site-packages")
            });
        if !has_venv_site_packages {
            return Err(format!(
                "venv {expected} site-packages is missing from sys.path"
            ));
        }
    }
    Ok(())
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    let normalize = |path: &Path| {
        let value = path
            .canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_string();
        if cfg!(windows) {
            value.to_lowercase()
        } else {
            value
        }
    };
    normalize(left) == normalize(right)
}

pub fn execute(params: &TaskExecuteParams, script_root: &Path, generation: u64) -> TaskResultData {
    let outcome = match resolve_script_path(script_root, &params.script).and_then(|path| {
        fs::read_to_string(&path)
            .map(|source| (path.clone(), source))
            .map_err(|error| format!("unable to read {}: {error}", path.display()))
    }) {
        Ok((path, source)) => Python::attach(|py| execute_in_python(py, params, &path, &source)),
        Err(error) => Err(ExecutionFailure::executor(error)),
    };

    match outcome {
        Ok((code, msg, data)) => TaskResultData {
            run_id: params.run_id.clone(),
            dispatch_id: params.dispatch_id.clone(),
            node_id: params.node_id.clone(),
            executor_generation: generation,
            outcome: if code == 200 {
                RunOutcome::Success
            } else {
                RunOutcome::BusinessError
            },
            error: (code != 200).then(|| TaskErrorDetail {
                kind: "business_error".to_owned(),
                message: msg.clone(),
                traceback: None,
            }),
            code,
            msg,
            data,
        },
        Err(error) => TaskResultData {
            run_id: params.run_id.clone(),
            dispatch_id: params.dispatch_id.clone(),
            node_id: params.node_id.clone(),
            executor_generation: generation,
            outcome: error.outcome,
            code: 500,
            msg: error.message.clone(),
            data: Value::Null,
            error: Some(TaskErrorDetail {
                kind: error.kind,
                message: error.message,
                traceback: error.traceback,
            }),
        },
    }
}

fn execute_in_python(
    py: Python<'_>,
    params: &TaskExecuteParams,
    path: &Path,
    source: &str,
) -> Result<(i64, String, Value), ExecutionFailure> {
    let source = CString::new(source)
        .map_err(|error| ExecutionFailure::executor(format!("script contains NUL: {error}")))?;
    let file_name = CString::new(path.to_string_lossy().as_bytes())
        .map_err(|error| ExecutionFailure::executor(error.to_string()))?;
    let module_name = CString::new(format!("jc_task_{}", params.script.replace('.', "_")))
        .map_err(|error| ExecutionFailure::executor(error.to_string()))?;
    let module = PyModule::from_code(py, source.as_c_str(), &file_name, &module_name)
        .map_err(|error| ExecutionFailure::python(py, error))?;
    let python_params = pythonize::pythonize(py, &params.params)
        .map_err(|error| ExecutionFailure::executor(error.to_string()))?;
    let result = module
        .call_method1("run_task", (python_params,))
        .map_err(|error| ExecutionFailure::python(py, error))?;
    let result = result
        .cast::<PyDict>()
        .map_err(|_| ExecutionFailure::executor("run_task must return a dict"))?;
    let code = required_field(result, "code")?
        .extract::<i64>()
        .map_err(|error| ExecutionFailure::executor(format!("invalid result code: {error}")))?;
    let msg = required_field(result, "msg")?
        .extract::<String>()
        .map_err(|error| ExecutionFailure::executor(format!("invalid result msg: {error}")))?;
    let data_object = result
        .get_item("data")
        .map_err(|error| ExecutionFailure::python(py, error))?
        .unwrap_or_else(|| py.None().into_bound(py));
    let data = pythonize::depythonize(&data_object)
        .map_err(|error| ExecutionFailure::executor(format!("invalid result data: {error}")))?;
    Ok((code, msg, data))
}

fn required_field<'py>(
    dict: &Bound<'py, PyDict>,
    key: &str,
) -> Result<Bound<'py, PyAny>, ExecutionFailure> {
    dict.get_item(key)
        .map_err(|error| ExecutionFailure::executor(error.to_string()))?
        .ok_or_else(|| ExecutionFailure::executor(format!("run_task result is missing {key}")))
}

fn format_python_traceback(py: Python<'_>, error: &PyErr) -> Option<String> {
    let traceback = PyModule::import(py, "traceback").ok()?;
    let lines = traceback
        .call_method1(
            "format_exception",
            (error.get_type(py), error.value(py), error.traceback(py)),
        )
        .and_then(|value| value.extract::<Vec<String>>())
        .ok()?;
    Some(lines.concat())
}
