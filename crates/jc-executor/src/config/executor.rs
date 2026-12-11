use std::{fs::File, sync::Mutex};

use once_cell::sync::Lazy;
use share_lib::{
    cfg_reader::read_config, data_structure::MailManErr, jc_protocol::DEFAULT_MAX_FRAME_BYTES,
};

#[derive(Debug, Clone)]
pub struct AllConfigs {
    pub log_path: String,
    pub log_level: String,
    pub script_dir: String,
    pub max_frame_bytes: usize,
}

impl AllConfigs {
    fn new() -> Self {
        Self {
            log_path: "log/executor.log".to_owned(),
            log_level: "INFO".to_owned(),
            script_dir: "script".to_owned(),
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
        }
    }

    pub fn reload(&mut self) -> Result<(), MailManErr<'static, String>> {
        self.reload_from(&mut CONFIG_FILE_HANDLE.lock().unwrap())
    }

    pub fn reload_from(&mut self, file: &mut File) -> Result<(), MailManErr<'static, String>> {
        let config = read_config(file)?;
        if let Some(value) = config["server_config"]["log_path"].as_str() {
            self.log_path = value.to_owned();
        }
        if let Some(value) = config["server_config"]["log_level"].as_str() {
            self.log_level = value.to_owned();
        }
        if let Some(value) = config["server_config"]["script_dir"].as_str() {
            self.script_dir = value.to_owned();
        }
        if let Some(value) = config["server_config"]["max_frame_bytes"].as_u64() {
            self.max_frame_bytes = usize::try_from(value).map_err(|error| {
                MailManErr::new(500, "Config Missing", Some(error.to_string()), 1)
            })?;
        }
        if self.max_frame_bytes == 0 {
            return Err(MailManErr::new(
                500,
                "Config Missing",
                Some("server_config:max_frame_bytes must be positive".to_owned()),
                1,
            ));
        }
        Ok(())
    }
}

pub static CONFIG_FILE_HANDLE: Lazy<Mutex<File>> = Lazy::new(|| {
    let path = std::env::current_dir()
        .expect("Unable to get workspace path")
        .join("job_center_executor.toml");
    let file = File::open(&path).expect("Unable to open executor config file");
    Mutex::new(file)
});

pub static GLOBAL_CONFIG: Lazy<Mutex<AllConfigs>> = Lazy::new(|| Mutex::new(AllConfigs::new()));
