/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Bridge that lets a WebDriver client talk to Compass on a Unix socket.
//!
//! The runner connects to `127.0.0.1:<port>`. Compass browsing TCP stays
//! under the Compass launch policy. This process does not turn TCP on.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Parsed bridge launch, including runner flags the Compass CLI does not take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLaunch {
    pub port: u16,
    pub compass: PathBuf,
    pub socket: PathBuf,
    pub headless: bool,
    pub closed: bool,
    pub tcp: bool,
    pub config: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub url: String,
}

impl Default for BridgeLaunch {
    fn default() -> Self {
        Self {
            port: 9515,
            compass: PathBuf::from("compass"),
            socket: std::env::temp_dir().join("compass-webdriver.sock"),
            headless: true,
            closed: false,
            tcp: false,
            config: None,
            report: None,
            url: "about:blank".into(),
        }
    }
}

/// Absorb wptrunner argv and Compass launch flags.
pub fn parse_bridge_args<I, S>(args: I) -> Result<BridgeLaunch, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut launch = BridgeLaunch::default();
    let mut args = args.into_iter().peekable();
    // Skip argv[0] when present.
    if let Some(first) = args.peek() {
        let first = first.as_ref();
        if !first.starts_with('-') && first != "about:blank" && !first.contains("://") {
            args.next();
        }
    }

    while let Some(arg) = args.next() {
        let arg = arg.as_ref();
        if arg == "--" {
            continue;
        }
        if let Some(value) = arg.strip_prefix("--webdriver=") {
            launch.port = parse_port(value)?;
            continue;
        }
        if arg == "--webdriver" {
            let value = args
                .next()
                .ok_or_else(|| "--webdriver needs a port".to_string())?;
            launch.port = parse_port(value.as_ref())?;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--port=") {
            launch.port = parse_port(value)?;
            continue;
        }
        if arg == "--port" {
            let value = args
                .next()
                .ok_or_else(|| "--port needs a port".to_string())?;
            launch.port = parse_port(value.as_ref())?;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--compass=") {
            launch.compass = PathBuf::from(value);
            continue;
        }
        if arg == "--compass" {
            let value = args
                .next()
                .ok_or_else(|| "--compass needs a path".to_string())?;
            launch.compass = PathBuf::from(value.as_ref());
            continue;
        }
        if let Some(value) = arg.strip_prefix("--webdriver-socket=") {
            launch.socket = PathBuf::from(value);
            continue;
        }
        if arg == "--webdriver-socket" {
            let value = args
                .next()
                .ok_or_else(|| "--webdriver-socket needs a path".to_string())?;
            launch.socket = PathBuf::from(value.as_ref());
            continue;
        }
        if arg == "--headless" {
            launch.headless = true;
            continue;
        }
        if arg == "--closed" {
            launch.closed = true;
            continue;
        }
        if arg == "--tcp" {
            // Forwarded only when the caller asks. The bridge never adds this.
            launch.tcp = true;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--config=") {
            launch.config = Some(PathBuf::from(value));
            continue;
        }
        if arg == "--config" {
            let value = args
                .next()
                .ok_or_else(|| "--config needs a path".to_string())?;
            launch.config = Some(PathBuf::from(value.as_ref()));
            continue;
        }
        if let Some(value) = arg.strip_prefix("--report=") {
            launch.report = Some(PathBuf::from(value));
            continue;
        }
        if arg == "--report" {
            let value = args
                .next()
                .ok_or_else(|| "--report needs a path".to_string())?;
            launch.report = Some(PathBuf::from(value.as_ref()));
            continue;
        }
        if arg == "--hard-fail"
            || arg == "--ignore-certificate-errors"
            || arg == "--enable-experimental-web-platform-features"
            || arg == "--temporary-storage"
        {
            continue;
        }
        if arg == "--window-size"
            || arg == "--certificate-path"
            || arg == "--prefs-file"
            || arg == "--config-dir"
            || arg == "--binary"
        {
            let _ = args.next();
            continue;
        }
        if arg.starts_with("--window-size=")
            || arg.starts_with("--certificate-path=")
            || arg.starts_with("--prefs-file=")
            || arg.starts_with("--config-dir=")
            || arg.starts_with("--pref=")
            || arg.starts_with("--pref")
        {
            if arg == "--pref" {
                let _ = args.next();
            }
            continue;
        }
        if arg.starts_with('-') {
            // Unknown runner flags stay on the bridge.
            if args
                .peek()
                .is_some_and(|next| !next.as_ref().starts_with('-'))
            {
                let _ = args.next();
            }
            continue;
        }
        launch.url = arg.to_string();
    }

    if launch.tcp && launch.closed {
        return Err("--tcp and --closed cannot be combined".into());
    }
    Ok(launch)
}

fn parse_port(value: &str) -> Result<u16, String> {
    value
        .parse()
        .map_err(|_| format!("invalid WebDriver port {value}"))
}

/// Start Compass, wait for the Unix WebDriver socket, then serve the runner port.
pub fn run_bridge(launch: &BridgeLaunch) -> io::Result<()> {
    let _ = std::fs::remove_file(&launch.socket);
    let mut child = start_compass(launch)?;
    if let Err(error) = wait_for_unix(&launch.socket, Duration::from_secs(60)) {
        let _ = child.kill();
        return Err(error);
    }

    let listener = TcpListener::bind(("127.0.0.1", launch.port))?;
    listener.set_nonblocking(false)?;
    log::info!("WebDriver bridge listening");

    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(io::Error::other(format!(
                "Compass exited before the bridge finished: {status}"
            )));
        }
        listener.set_nonblocking(true)?;
        match listener.accept() {
            Ok((stream, _)) => {
                listener.set_nonblocking(false)?;
                let socket = launch.socket.clone();
                thread::spawn(move || {
                    if let Err(error) = forward_connection(stream, &socket) {
                        log::warn!("WebDriver bridge connection ended: {error}");
                    }
                });
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
}

fn start_compass(launch: &BridgeLaunch) -> io::Result<Child> {
    let mut command = Command::new(&launch.compass);
    command
        .arg("--webdriver-socket")
        .arg(&launch.socket)
        .arg(&launch.url)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if launch.headless {
        command.arg("--headless");
    }
    if launch.closed {
        command.arg("--closed");
    }
    if launch.tcp {
        command.arg("--tcp");
    }
    if let Some(path) = &launch.config {
        command.arg("--config").arg(path);
    }
    if let Some(path) = &launch.report {
        command.arg("--report").arg(path);
    }
    command.spawn()
}

fn wait_for_unix(path: &Path, timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    let mut last = io::Error::new(io::ErrorKind::NotFound, "WebDriver socket missing");
    while Instant::now() < deadline {
        match UnixStream::connect(path) {
            Ok(_) => return Ok(()),
            Err(error) => {
                last = error;
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Err(last)
}

fn forward_connection(tcp: TcpStream, socket: &Path) -> io::Result<()> {
    let unix = UnixStream::connect(socket)?;
    let mut tcp_read = tcp.try_clone()?;
    let mut tcp_write = tcp;
    let mut unix_read = unix.try_clone()?;
    let mut unix_write = unix;

    let uplink = thread::spawn(move || copy_tcp_to_unix(&mut tcp_read, &mut unix_write));
    let downlink = copy_unix_to_tcp(&mut unix_read, &mut tcp_write);
    match uplink.join() {
        Ok(Ok(())) | Ok(Err(_)) | Err(_) => {}
    }
    downlink
}

fn copy_tcp_to_unix(reader: &mut TcpStream, writer: &mut UnixStream) -> io::Result<()> {
    copy_bytes(reader, writer)?;
    writer.shutdown(Shutdown::Write)?;
    Ok(())
}

fn copy_unix_to_tcp(reader: &mut UnixStream, writer: &mut TcpStream) -> io::Result<()> {
    copy_bytes(reader, writer)?;
    writer.shutdown(Shutdown::Write)?;
    Ok(())
}

fn copy_bytes(reader: &mut impl Read, writer: &mut impl Write) -> io::Result<()> {
    let mut buffer = [0u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        writer.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absorbs_runner_argv_and_keeps_closed_policy() {
        let launch = parse_bridge_args([
            "compass-webdriver-bridge",
            "--webdriver=9515",
            "--hard-fail",
            "--ignore-certificate-errors",
            "--enable-experimental-web-platform-features",
            "--window-size",
            "800x600",
            "about:blank",
            "--certificate-path",
            "/tmp/ca.pem",
            "--headless",
            "--prefs-file",
            "resources/wpt-prefs.json",
            "--closed",
        ])
        .unwrap();
        assert_eq!(launch.port, 9515);
        assert!(launch.headless);
        assert!(launch.closed);
        assert!(!launch.tcp);
        assert_eq!(launch.url, "about:blank");
    }

    #[test]
    fn does_not_turn_tcp_on_unless_asked() {
        let launch = parse_bridge_args(["bridge", "--webdriver=7000", "--closed"]).unwrap();
        assert!(!launch.tcp);
        assert!(launch.closed);
        assert!(launch.config.is_none());
        assert!(launch.report.is_none());
    }

    #[test]
    fn forwards_config_and_report_for_one_process() {
        let launch = parse_bridge_args([
            "bridge",
            "--webdriver=9515",
            "--config",
            "/tmp/compass-tcp.toml",
            "--report=/tmp/compass-tcp.report",
        ])
        .unwrap();
        assert_eq!(
            launch.config.as_deref(),
            Some(std::path::Path::new("/tmp/compass-tcp.toml"))
        );
        assert_eq!(
            launch.report.as_deref(),
            Some(std::path::Path::new("/tmp/compass-tcp.report"))
        );
        assert!(!launch.tcp);
        assert!(!launch.closed);
    }
}
