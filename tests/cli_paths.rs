//! Command-line paths use the native OS encoding. Unix arguments can contain invalid UTF-8.
#![cfg(unix)]

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::Command;

#[test]
fn paths_command_accepts_a_non_unicode_config_argument() {
    let config = OsStr::from_bytes(b"noble-\xff.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_noble"))
        .arg("--config")
        .arg(config)
        .arg("--paths")
        .env("NOBLE_HOME", std::env::temp_dir())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with(&format!("config: {}\n", config.to_string_lossy())), "{stdout}");
}

// Not every Unix filesystem can create these filenames.
#[cfg(target_os = "linux")]
#[test]
fn native_start_directory_and_doctor_config_keep_the_exact_path() {
    let base = std::env::temp_dir().join(format!("noble-cli-path-{}", std::process::id()));
    let sub = base.join(OsStr::from_bytes(b"project-\xff"));
    let config = sub.join(OsStr::from_bytes(b"noble-\xff.toml"));
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(&config, "# valid config").unwrap();

    let relative = noble::util::resolve_start_dir_os(OsStr::from_bytes(b"project-\xff"), &base, None);
    let tilde = noble::util::resolve_start_dir_os(OsStr::from_bytes(b"~/project-\xff"), &base, Some(&base));
    let doctor = Command::new(env!("CARGO_BIN_EXE_noble"))
        .arg("doctor")
        .arg("--config")
        .arg(&config)
        .env("NOBLE_HOME", &base)
        .env(noble::ai::ISOLATED_ENV, "1")
        .output()
        .unwrap();

    std::fs::remove_dir_all(&base).unwrap();
    assert_eq!(relative.unwrap(), sub);
    assert_eq!(tilde.unwrap(), sub);
    assert!(doctor.status.success(), "{}", String::from_utf8_lossy(&doctor.stderr));
    let report = String::from_utf8(doctor.stdout).unwrap();
    assert!(report.lines().any(|line| line.contains("config.toml parses") && line.ends_with("yes")), "{report}");
}
