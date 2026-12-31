/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::process::Command;

#[test]
fn compass_reports_privacy_defaults_on() {
    let config_home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_compass"))
        .arg("--status")
        .env("XDG_CONFIG_HOME", config_home.path())
        .output()
        .expect("run compass --status");

    assert!(
        output.status.success(),
        "compass exited with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Fingerprint resistance: on"),
        "stdout was: {stdout}"
    );
    assert!(
        stdout.contains("Tracker blocking: on"),
        "stdout was: {stdout}"
    );
    assert!(stdout.contains("HTTPS-only: on"), "stdout was: {stdout}");
}

#[test]
fn compass_loads_config_and_reports_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        r#"
        [privacy]
        fingerprint_resistance = false
        block_trackers = true
        https_only = false
        "#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_compass"))
        .arg("--status")
        .arg("--config")
        .arg(&path)
        .output()
        .expect("run compass --status --config");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Fingerprint resistance: off"));
    assert!(stdout.contains("Tracker blocking: on"));
    assert!(stdout.contains("HTTPS-only: off"));
}
