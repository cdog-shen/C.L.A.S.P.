use std::path::Path;

use jc_worker::config::worker::parse_interpreters;

#[test]
fn default_profile_and_named_profiles_are_parsed() {
    let config: serde_json::Map<String, serde_json::Value> = toml::from_str(
        r#"
        [interpreters.default]
        home = "/venv/default"
        pool_size = 2

        [interpreters.py314]
        home = 'C:\pyenv\py314'
        pool_size = 1
        executor_binary = './jc-executor-py314.exe'
        "#,
    )
    .unwrap();
    let profiles = parse_interpreters(&config).unwrap();
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles["default"].pool_size, 2);
    assert_eq!(
        profiles["py314"].executor_path("./jc-executor"),
        Path::new("./jc-executor-py314.exe")
    );
    let executable = profiles["py314"].executable_path();
    if cfg!(windows) {
        assert!(executable.ends_with("Scripts/python.exe"));
    } else {
        assert!(executable.ends_with("bin/python"));
    }
}

#[test]
fn default_profile_is_required() {
    let config: serde_json::Map<String, serde_json::Value> = toml::from_str(
        r#"
        [interpreters.other]
        home = "/venv/other"
        pool_size = 1
        "#,
    )
    .unwrap();
    let error = parse_interpreters(&config).unwrap_err();
    assert!(error.msg.unwrap().contains("default"));
}

#[test]
fn invalid_names_and_pool_sizes_are_rejected() {
    let config: serde_json::Map<String, serde_json::Value> = toml::from_str(
        r#"
        [interpreters.default]
        home = "/venv/default"
        pool_size = 0
        "#,
    )
    .unwrap();
    assert!(parse_interpreters(&config).is_err());
}
