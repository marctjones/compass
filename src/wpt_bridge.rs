/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Bridge that lets a WebDriver client talk to Compass on a Unix socket.
//!
//! The runner connects to `127.0.0.1:<port>`. Compass browsing TCP stays
//! under the Compass launch policy. This process does not turn TCP on.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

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
    /// Unix socket the browser uses to reach local wptserve.
    pub wpt_unix_socket: Option<PathBuf>,
    /// Named pipe the browser uses to reach local wptserve.
    pub wpt_pipe: Option<PathBuf>,
    /// Local wptserve HTTP port the Unix or pipe front forwards to.
    pub wpt_port: u16,
    /// Extra PEM roots forwarded to Compass. Ordinary browsing leaves this unset.
    pub certificate_path: Option<PathBuf>,
    /// Ask Compass to accept the presented TLS certificate.
    pub ignore_certificate_errors: bool,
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
            wpt_unix_socket: None,
            wpt_pipe: None,
            wpt_port: 8000,
            certificate_path: None,
            ignore_certificate_errors: false,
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
        if let Some(value) = arg.strip_prefix("--wpt-unix-socket=") {
            launch.wpt_unix_socket = Some(PathBuf::from(value));
            continue;
        }
        if arg == "--wpt-unix-socket" {
            let value = args
                .next()
                .ok_or_else(|| "--wpt-unix-socket needs a path".to_string())?;
            launch.wpt_unix_socket = Some(PathBuf::from(value.as_ref()));
            continue;
        }
        if let Some(value) = arg.strip_prefix("--wpt-pipe=") {
            launch.wpt_pipe = Some(PathBuf::from(value));
            continue;
        }
        if arg == "--wpt-pipe" {
            let value = args
                .next()
                .ok_or_else(|| "--wpt-pipe needs a path".to_string())?;
            launch.wpt_pipe = Some(PathBuf::from(value.as_ref()));
            continue;
        }
        if let Some(value) = arg.strip_prefix("--wpt-port=") {
            launch.wpt_port = parse_port(value)?;
            continue;
        }
        if arg == "--wpt-port" {
            let value = args
                .next()
                .ok_or_else(|| "--wpt-port needs a port".to_string())?;
            launch.wpt_port = parse_port(value.as_ref())?;
            continue;
        }
        if arg == "--ignore-certificate-errors" {
            launch.ignore_certificate_errors = true;
            continue;
        }
        if arg == "--certificate-path" {
            let value = args
                .next()
                .ok_or_else(|| "--certificate-path needs a path".to_string())?;
            launch.certificate_path = Some(PathBuf::from(value.as_ref()));
            continue;
        }
        if let Some(value) = arg.strip_prefix("--certificate-path=") {
            launch.certificate_path = Some(PathBuf::from(value));
            continue;
        }
        if arg == "--hard-fail"
            || arg == "--enable-experimental-web-platform-features"
            || arg == "--temporary-storage"
        {
            continue;
        }
        if arg == "--window-size"
            || arg == "--prefs-file"
            || arg == "--config-dir"
            || arg == "--binary"
        {
            let _ = args.next();
            continue;
        }
        if arg.starts_with("--window-size=")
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
    if launch.wpt_unix_socket.is_some() && launch.wpt_pipe.is_some() {
        return Err("--wpt-unix-socket and --wpt-pipe cannot be combined".into());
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

    if let Some(path) = &launch.wpt_unix_socket {
        if let Err(error) = start_wpt_unix_front(path, launch.wpt_port) {
            let _ = child.kill();
            return Err(error);
        }
        if let Err(error) = start_wpt_sibling_fronts(path, launch.wpt_port, launch.port, "unix") {
            let _ = child.kill();
            return Err(error);
        }
    }
    if let Some(path) = &launch.wpt_pipe {
        if let Err(error) = start_wpt_pipe_front(path, launch.wpt_port) {
            let _ = child.kill();
            return Err(error);
        }
        if let Err(error) = start_wpt_sibling_fronts(path, launch.wpt_port, launch.port, "pipe") {
            let _ = child.kill();
            return Err(error);
        }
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
                let wpt_front = wpt_front_path(launch);
                let wpt_port = launch.wpt_port;
                thread::spawn(move || {
                    if let Err(error) = forward_connection(
                        stream,
                        &socket,
                        wpt_front
                            .as_ref()
                            .map(|(path, egress)| (path.as_path(), *egress)),
                        wpt_port,
                    ) {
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

fn wpt_front_path(launch: &BridgeLaunch) -> Option<(PathBuf, &'static str)> {
    if let Some(path) = &launch.wpt_pipe {
        return Some((path.clone(), "pipe"));
    }
    launch
        .wpt_unix_socket
        .as_ref()
        .map(|path| (path.clone(), "unix"))
}

/// Bind the pipe HTTP front and forward browser HTTP to local wptserve.
///
/// The front is a named pipe (FIFO). One request is served at a time.
/// The Host header names the wptserve port. `port` is the fallback when Host
/// omits a port.
pub fn start_wpt_pipe_front(pipe: &Path, port: u16) -> io::Result<()> {
    let back = PathBuf::from(format!("{}.back", pipe.display()));
    let _ = std::fs::remove_file(pipe);
    let _ = std::fs::remove_file(&back);
    let status = Command::new("mkfifo").arg(pipe).status()?;
    if !status.success() {
        return Err(io::Error::other("mkfifo failed"));
    }
    let back_status = Command::new("mkfifo").arg(&back).status()?;
    if !back_status.success() {
        return Err(io::Error::other("mkfifo failed"));
    }
    if !std::fs::metadata(pipe)?.file_type().is_fifo() {
        return Err(io::Error::other("pipe front is not a named pipe"));
    }
    log::info!("WPT pipe HTTP front listening");
    let pipe = pipe.to_path_buf();
    thread::spawn(move || {
        if let Err(error) = serve_pipe_http(&pipe, port) {
            log::warn!("WPT pipe HTTP front ended: {error}");
        }
    });
    Ok(())
}

fn serve_pipe_http(pipe: &Path, port: u16) -> io::Result<()> {
    loop {
        let back = PathBuf::from(format!("{}.back", pipe.display()));
        let mut reader = OpenOptions::new().read(true).open(pipe)?;
        let mut first = [0u8; 1];
        let read = reader.read(&mut first)?;
        if read == 0 {
            continue;
        }
        if first[0] == 0x16 {
            let writer = OpenOptions::new().write(true).open(&back)?;
            if let Err(error) = forward_pipe_duplex(reader, writer, &[first[0]], port) {
                log::warn!("WPT pipe TLS front connection ended: {error}");
            }
            continue;
        }
        let mut request = vec![first[0]];
        let mut chunk = [0u8; 1024];
        while find_header_end(&request).is_none() {
            let read = reader.read(&mut chunk)?;
            if read == 0 {
                break;
            }
            request.extend_from_slice(&chunk[..read]);
            if request.len() > 1024 * 1024 {
                break;
            }
        }
        if request.is_empty() {
            continue;
        }
        if is_websocket_upgrade(&request) {
            let dest = host_port_from_request(&request, port);
            let writer = OpenOptions::new().write(true).open(&back)?;
            if let Err(error) = forward_pipe_duplex(reader, writer, &request, dest) {
                log::warn!("WPT pipe WebSocket front connection ended: {error}");
            }
            continue;
        }
        reader.read_to_end(&mut request)?;
        drop(reader);
        match forward_pipe_http_to_wptserve(&request, port) {
            Ok(response) => {
                let mut writer = OpenOptions::new().write(true).open(pipe)?;
                writer.write_all(&response)?;
                writer.flush()?;
            }
            Err(error) => {
                log::warn!("WPT pipe HTTP front connection ended: {error}");
            }
        }
    }
}

fn is_websocket_upgrade(request: &[u8]) -> bool {
    let header_end = find_header_end(request).unwrap_or(request.len());
    let headers = String::from_utf8_lossy(&request[..header_end]).to_ascii_lowercase();
    headers.contains("upgrade: websocket")
}

fn forward_pipe_duplex(
    mut reader: std::fs::File,
    mut writer: std::fs::File,
    pending: &[u8],
    port: u16,
) -> io::Result<()> {
    let tcp = TcpStream::connect(("127.0.0.1", port))?;
    let mut tcp_read = tcp.try_clone()?;
    let mut tcp_write = tcp;
    if !pending.is_empty() {
        tcp_write.write_all(pending)?;
        tcp_write.flush()?;
    }
    let uplink = thread::spawn(move || {
        copy_bytes(&mut reader, &mut tcp_write)?;
        let _ = tcp_write.shutdown(Shutdown::Write);
        Ok::<(), io::Error>(())
    });
    copy_bytes(&mut tcp_read, &mut writer)?;
    match uplink.join() {
        Ok(Ok(())) | Ok(Err(_)) | Err(_) => {}
    }
    Ok(())
}

fn forward_pipe_http_to_wptserve(request: &[u8], fallback_port: u16) -> io::Result<Vec<u8>> {
    let port = host_port_from_request(request, fallback_port);
    let mut tcp = TcpStream::connect(("127.0.0.1", port))?;
    tcp.write_all(request)?;
    tcp.flush()?;
    tcp.shutdown(Shutdown::Write)?;
    let mut response = Vec::new();
    tcp.read_to_end(&mut response)?;
    Ok(response)
}

/// Bind the Unix HTTP front and forward browser HTTP to local wptserve.
///
/// The Host header names the wptserve port. `port` is the fallback when Host
/// omits a port.
pub fn start_wpt_unix_front(socket: &Path, port: u16) -> io::Result<()> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    log::info!("WPT Unix HTTP front listening");
    thread::spawn(move || {
        for incoming in listener.incoming() {
            match incoming {
                Ok(unix) => {
                    thread::spawn(move || {
                        if let Err(error) = forward_unix_http_to_wptserve(unix, port) {
                            log::warn!("WPT Unix HTTP front connection ended: {error}");
                        }
                    });
                }
                Err(error) => {
                    log::warn!("WPT Unix HTTP front accept failed: {error}");
                    break;
                }
            }
        }
    });
    Ok(())
}

fn forward_unix_http_to_wptserve(mut unix: UnixStream, fallback_port: u16) -> io::Result<()> {
    let mut first = [0u8; 1];
    let read = unix.read(&mut first)?;
    if read == 0 {
        return Ok(());
    }
    if first[0] == 0x16 {
        return forward_unix_bytes(unix, &[first[0]], fallback_port);
    }
    let mut pending = vec![first[0]];
    let mut chunk = [0u8; 1024];
    while find_header_end(&pending).is_none() {
        let read = unix.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        pending.extend_from_slice(&chunk[..read]);
        if pending.len() > 1024 * 1024 {
            break;
        }
    }
    let port = host_port_from_request(&pending, fallback_port);
    forward_unix_bytes(unix, &pending, port)
}

fn forward_unix_bytes(unix: UnixStream, pending: &[u8], port: u16) -> io::Result<()> {
    let tcp = TcpStream::connect(("127.0.0.1", port))?;
    let mut unix_read = unix.try_clone()?;
    let mut unix_write = unix;
    let mut tcp_read = tcp.try_clone()?;
    let mut tcp_write = tcp;
    if !pending.is_empty() {
        tcp_write.write_all(pending)?;
        tcp_write.flush()?;
    }
    let uplink = thread::spawn(move || {
        copy_bytes(&mut unix_read, &mut tcp_write)?;
        tcp_write.shutdown(Shutdown::Write)?;
        Ok::<(), io::Error>(())
    });
    copy_bytes(&mut tcp_read, &mut unix_write)?;
    unix_write.shutdown(Shutdown::Write)?;
    match uplink.join() {
        Ok(Ok(())) | Ok(Err(_)) | Err(_) => {}
    }
    Ok(())
}

/// Rewrite a stock WPT HTTP or HTTPS navigate onto the Unix socket that names the test host.
///
/// `port` is used only when the stock URL omits a port.
pub fn rewrite_wpt_navigate(url: &str, socket: &Path, port: u16) -> String {
    rewrite_wpt_navigate_on(url, socket, port, "unix")
}

/// Rewrite a stock WPT HTTP or HTTPS navigate onto the named pipe that names the test host.
///
/// `port` is used only when the stock URL omits a port.
pub fn rewrite_wpt_navigate_pipe(url: &str, pipe: &Path, port: u16) -> String {
    rewrite_wpt_navigate_on(url, pipe, port, "pipe")
}

fn front_endpoint(endpoint: &Path, port: u16, fallback_port: u16) -> PathBuf {
    if port == fallback_port {
        endpoint.to_path_buf()
    } else {
        PathBuf::from(format!("{}.{}", endpoint.display(), port))
    }
}

fn started_fronts() -> &'static Mutex<HashSet<PathBuf>> {
    static STARTED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    STARTED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn remember_front(path: &Path) -> bool {
    started_fronts()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(path.to_path_buf())
}

/// Start sibling Unix or pipe fronts for other local wptserve ports.
///
/// HTTPS and WSS cannot name the destination port in a TLS ClientHello, so each
/// extra port gets `{endpoint}.{port}`. Cleartext HTTP can stay on the base
/// front and follow the Host header.
fn start_wpt_sibling_fronts(
    endpoint: &Path,
    fallback_port: u16,
    bridge_port: u16,
    egress: &str,
) -> io::Result<()> {
    remember_front(endpoint);
    for port in loopback_listen_ports() {
        if port == fallback_port || port == bridge_port {
            continue;
        }
        start_sibling_front(endpoint, port, egress)?;
    }
    Ok(())
}

fn start_sibling_front(endpoint: &Path, port: u16, egress: &str) -> io::Result<()> {
    let sibling = front_endpoint(endpoint, port, 0);
    if !remember_front(&sibling) {
        return Ok(());
    }
    if egress == "pipe" {
        start_wpt_pipe_front(&sibling, port)
    } else {
        start_wpt_unix_front(&sibling, port)
    }
}

fn loopback_listen_ports() -> Vec<u16> {
    let mut ports = Vec::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 || cols[3] != "0A" {
                continue;
            }
            let Some(port_hex) = cols[1].rsplit(':').next() else {
                continue;
            };
            if let Ok(port) = u16::from_str_radix(port_hex, 16) {
                ports.push(port);
            }
        }
    }
    ports.sort_unstable();
    ports.dedup();
    ports
}

fn rewrite_wpt_navigate_on(url: &str, endpoint: &Path, fallback_port: u16, egress: &str) -> String {
    if url.starts_with("http::unix//")
        || url.starts_with("https::unix//")
        || url.starts_with("ws::unix//")
        || url.starts_with("wss::unix//")
        || url.starts_with("http::pipe//")
        || url.starts_with("https::pipe//")
        || url.starts_with("ws::pipe//")
        || url.starts_with("wss::pipe//")
    {
        return url.to_string();
    }
    let (scheme, rest) = if let Some(rest) = url.strip_prefix("https://") {
        ("https", rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = url.strip_prefix("wss://") {
        ("wss", rest)
    } else if let Some(rest) = url.strip_prefix("ws://") {
        ("ws", rest)
    } else {
        return url.to_string();
    };
    let (hostport, path) = match rest.split_once('/') {
        Some((hostport, path)) => (hostport, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = split_host_port(hostport, fallback_port);
    if !is_wpt_host(host) {
        return url.to_string();
    }
    let endpoint = if scheme == "https" || scheme == "wss" {
        front_endpoint(endpoint, port, fallback_port)
    } else {
        endpoint.to_path_buf()
    };
    let endpoint = endpoint.to_string_lossy();
    let endpoint = if endpoint.starts_with('/') {
        endpoint.into_owned()
    } else {
        format!("/{endpoint}")
    };
    format!("{scheme}::{egress}//{host}:{port}{endpoint}{path}")
}

fn split_host_port(hostport: &str, fallback_port: u16) -> (&str, u16) {
    if let Some((host, port)) = hostport.rsplit_once(':') {
        if !host.is_empty() && !host.contains(']') {
            if let Ok(port) = port.parse() {
                return (host, port);
            }
        }
    }
    (hostport, fallback_port)
}

fn host_port_from_request(request: &[u8], fallback_port: u16) -> u16 {
    let header_end = find_header_end(request).unwrap_or(request.len());
    let headers = String::from_utf8_lossy(&request[..header_end]);
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("host") {
            let (_, port) = split_host_port(value.trim(), fallback_port);
            return port;
        }
    }
    fallback_port
}

fn is_wpt_host(host: &str) -> bool {
    host == "web-platform.test"
        || host.ends_with(".web-platform.test")
        || host == "not-web-platform.test"
        || host.ends_with(".not-web-platform.test")
}

fn rewrite_navigate_request(request: &[u8], endpoint: &Path, port: u16, egress: &str) -> Vec<u8> {
    let Some(header_end) = find_header_end(request) else {
        return request.to_vec();
    };
    let headers = &request[..header_end];
    let body = &request[header_end..];
    let header_text = String::from_utf8_lossy(headers);
    let mut lines = header_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        return request.to_vec();
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if method != "POST" || !path.ends_with("/url") {
        return request.to_vec();
    }
    let Ok(mut json) = serde_json::from_slice::<Value>(body) else {
        return request.to_vec();
    };
    let Some(url) = json.get("url").and_then(Value::as_str) else {
        return request.to_vec();
    };
    let rewritten = rewrite_wpt_navigate_on(url, endpoint, port, egress);
    if rewritten == url {
        return request.to_vec();
    }
    if rewritten.starts_with("https::") || rewritten.starts_with("wss::") {
        if let Some((_, rest)) = rewritten.split_once("//") {
            let hostport = rest.split('/').next().unwrap_or(rest);
            let (_, dest_port) = split_host_port(hostport, port);
            if dest_port != port {
                let _ = start_sibling_front(endpoint, dest_port, egress);
            }
        }
    }
    json["url"] = Value::String(rewritten);
    let new_body = match serde_json::to_vec(&json) {
        Ok(body) => body,
        Err(_) => return request.to_vec(),
    };
    let mut rewritten_headers = String::new();
    for (index, line) in header_text
        .trim_end_matches("\r\n")
        .split("\r\n")
        .enumerate()
    {
        if index > 0 && line.to_ascii_lowercase().starts_with("content-length:") {
            rewritten_headers.push_str(&format!("Content-Length: {}\r\n", new_body.len()));
            continue;
        }
        rewritten_headers.push_str(line);
        rewritten_headers.push_str("\r\n");
    }
    rewritten_headers.push_str("\r\n");
    let mut out = rewritten_headers.into_bytes();
    out.extend_from_slice(&new_body);
    out
}

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

struct BufferedConn<R> {
    reader: R,
    pending: Vec<u8>,
}

impl<R: Read> BufferedConn<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            pending: Vec::new(),
        }
    }

    fn read_http_message(&mut self) -> io::Result<Vec<u8>> {
        loop {
            if let Some(total) = http_message_len(&self.pending)? {
                let message = self.pending[..total].to_vec();
                self.pending.drain(..total);
                return Ok(message);
            }
            let mut chunk = [0u8; 4096];
            let read = self.reader.read(&mut chunk)?;
            if read == 0 {
                if self.pending.is_empty() {
                    return Ok(Vec::new());
                }
                return Ok(std::mem::take(&mut self.pending));
            }
            self.pending.extend_from_slice(&chunk[..read]);
            if self.pending.len() > 8 * 1024 * 1024 {
                return Err(io::Error::other("HTTP message too large"));
            }
        }
    }
}

fn http_message_len(buf: &[u8]) -> io::Result<Option<usize>> {
    let Some(header_end) = find_header_end(buf) else {
        return Ok(None);
    };
    let headers = String::from_utf8_lossy(&buf[..header_end]);
    if transfer_encoding_chunked(&headers) {
        return chunked_message_len(buf, header_end);
    }
    let content_length = content_length_of(&headers).unwrap_or(0);
    let total = header_end.saturating_add(content_length);
    if buf.len() < total {
        Ok(None)
    } else {
        Ok(Some(total))
    }
}

fn content_length_of(headers: &str) -> Option<usize> {
    headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("content-length") {
            value.trim().parse::<usize>().ok()
        } else {
            None
        }
    })
}

fn transfer_encoding_chunked(headers: &str) -> bool {
    headers.lines().any(|line| {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    })
}

fn chunked_message_len(buf: &[u8], mut pos: usize) -> io::Result<Option<usize>> {
    loop {
        let Some(rel) = buf[pos..].windows(2).position(|window| window == b"\r\n") else {
            return Ok(None);
        };
        let line = std::str::from_utf8(&buf[pos..pos + rel]).unwrap_or("");
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| io::Error::other("invalid chunked HTTP size"))?;
        pos += rel + 2;
        if size == 0 {
            if buf.len() < pos + 2 {
                return Ok(None);
            }
            if buf[pos..].starts_with(b"\r\n") {
                return Ok(Some(pos + 2));
            }
            let Some(trailer_end) = find_header_end(&buf[pos..]) else {
                return Ok(None);
            };
            return Ok(Some(pos + trailer_end));
        }
        let chunk_end = pos.saturating_add(size).saturating_add(2);
        if buf.len() < chunk_end {
            return Ok(None);
        }
        pos = chunk_end;
    }
}

fn copy_rewritten_http_requests(
    reader: &mut TcpStream,
    writer: &mut UnixStream,
    endpoint: &Path,
    wpt_port: u16,
    egress: &str,
) -> io::Result<()> {
    let mut conn = BufferedConn::new(reader);
    loop {
        let request = conn.read_http_message()?;
        if request.is_empty() {
            break;
        }
        let request = rewrite_navigate_request(&request, endpoint, wpt_port, egress);
        writer.write_all(&request)?;
        writer.flush()?;
    }
    writer.shutdown(Shutdown::Write)?;
    Ok(())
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
    if let Some(path) = &launch.certificate_path {
        command.arg("--certificate-path").arg(path);
    }
    if launch.ignore_certificate_errors {
        command.arg("--ignore-certificate-errors");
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

fn forward_connection(
    tcp: TcpStream,
    socket: &Path,
    wpt_front: Option<(&Path, &str)>,
    wpt_port: u16,
) -> io::Result<()> {
    let unix = UnixStream::connect(socket)?;
    let mut tcp_read = tcp.try_clone()?;
    let mut tcp_write = tcp;
    let mut unix_read = unix.try_clone()?;
    let mut unix_write = unix;

    let uplink = if let Some((endpoint, egress)) = wpt_front {
        let endpoint = endpoint.to_path_buf();
        let egress = egress.to_string();
        thread::spawn(move || {
            copy_rewritten_http_requests(
                &mut tcp_read,
                &mut unix_write,
                &endpoint,
                wpt_port,
                &egress,
            )
        })
    } else {
        thread::spawn(move || copy_tcp_to_unix(&mut tcp_read, &mut unix_write))
    };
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
        assert!(launch.ignore_certificate_errors);
        assert_eq!(
            launch.certificate_path.as_deref(),
            Some(std::path::Path::new("/tmp/ca.pem"))
        );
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

    #[test]
    fn parses_unix_front_flags() {
        let launch = parse_bridge_args([
            "bridge",
            "--webdriver=9515",
            "--wpt-unix-socket",
            "/tmp/compass-wpt.sock",
            "--wpt-port=8000",
        ])
        .unwrap();
        assert_eq!(
            launch.wpt_unix_socket.as_deref(),
            Some(std::path::Path::new("/tmp/compass-wpt.sock"))
        );
        assert_eq!(launch.wpt_port, 8000);
        assert!(launch.wpt_pipe.is_none());
        assert!(!launch.tcp);
    }

    #[test]
    fn parses_pipe_front_flags() {
        let launch = parse_bridge_args([
            "bridge",
            "--webdriver=9515",
            "--wpt-pipe",
            "/tmp/compass-wpt.pipe",
            "--wpt-port=8000",
        ])
        .unwrap();
        assert_eq!(
            launch.wpt_pipe.as_deref(),
            Some(std::path::Path::new("/tmp/compass-wpt.pipe"))
        );
        assert!(launch.wpt_unix_socket.is_none());
        assert_eq!(launch.wpt_port, 8000);
        assert!(!launch.tcp);
    }

    #[test]
    fn rewrites_stock_wpt_navigate_onto_unix() {
        let rewritten = rewrite_wpt_navigate(
            "http://web-platform.test:8000/js/builtins/Math.max.html",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            rewritten,
            "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/js/builtins/Math.max.html"
        );
        let already = rewrite_wpt_navigate(
            "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/testharness_runner.html",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            already,
            "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/testharness_runner.html"
        );
    }

    #[test]
    fn rewrites_stock_wpt_navigate_onto_pipe() {
        let rewritten = rewrite_wpt_navigate_pipe(
            "http://web-platform.test:8000/js/builtins/Math.max.html",
            std::path::Path::new("/tmp/compass-wpt.pipe"),
            8000,
        );
        assert_eq!(
            rewritten,
            "http::pipe//web-platform.test:8000/tmp/compass-wpt.pipe/js/builtins/Math.max.html"
        );
        let already = rewrite_wpt_navigate_pipe(
            "http::pipe//web-platform.test:8000/tmp/compass-wpt.pipe/testharness_runner.html",
            std::path::Path::new("/tmp/compass-wpt.pipe"),
            8000,
        );
        assert_eq!(
            already,
            "http::pipe//web-platform.test:8000/tmp/compass-wpt.pipe/testharness_runner.html"
        );
    }

    #[test]
    fn rewrites_https_and_http2_navigates_keeping_the_real_port() {
        let https = rewrite_wpt_navigate(
            "https://web-platform.test:8443/FileAPI/BlobURL/cross-partition-navigation.https.html",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            https,
            "https::unix//web-platform.test:8443/tmp/compass-wpt.sock.8443/FileAPI/BlobURL/cross-partition-navigation.https.html"
        );
        let http2 = rewrite_wpt_navigate_pipe(
            "https://web-platform.test:9000/fetch/api/basic/status.h2.any.html",
            std::path::Path::new("/tmp/compass-wpt.pipe"),
            8000,
        );
        assert_eq!(
            http2,
            "https::pipe//web-platform.test:9000/tmp/compass-wpt.pipe.9000/fetch/api/basic/status.h2.any.html"
        );
        let websocket = rewrite_wpt_navigate(
            "ws://web-platform.test:8888/echo",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            websocket,
            "ws::unix//web-platform.test:8888/tmp/compass-wpt.sock/echo"
        );
        let wss = rewrite_wpt_navigate(
            "wss://web-platform.test:8889/echo",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            wss,
            "wss::unix//web-platform.test:8889/tmp/compass-wpt.sock.8889/echo"
        );
        let alternate = rewrite_wpt_navigate(
            "http://www.web-platform.test:8001/common/blank.html",
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
        );
        assert_eq!(
            alternate,
            "http::unix//www.web-platform.test:8001/tmp/compass-wpt.sock/common/blank.html"
        );
    }

    #[test]
    fn rewrites_webdriver_navigate_body() {
        let request = b"POST /session/abc/url HTTP/1.1\r\nContent-Length: 63\r\n\r\n{\"url\":\"http://web-platform.test:8000/testharness_runner.html\"}";
        let rewritten = rewrite_navigate_request(
            request,
            std::path::Path::new("/tmp/compass-wpt.sock"),
            8000,
            "unix",
        );
        let text = String::from_utf8(rewritten).unwrap();
        assert!(text.contains(
            "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/testharness_runner.html"
        ));
        assert!(text.contains("Content-Length:"));
    }

    #[test]
    fn unix_front_forwards_http_to_local_wptserve() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let read = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..read]);
            assert!(request.starts_with("GET /js/builtins/Math.max.html "));
            assert!(request
                .to_ascii_lowercase()
                .contains(&format!("host: web-platform.test:{port}")));
            let body = b"ok";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        let socket =
            std::env::temp_dir().join(format!("compass-wpt-front-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        start_wpt_unix_front(&socket, port).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut client = loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                Err(error) => panic!("unix front did not accept: {error}"),
            }
        };
        client
            .write_all(
                format!(
                    "GET /js/builtins/Math.max.html HTTP/1.1\r\nHost: web-platform.test:{port}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut response = Vec::new();
        client.read_to_end(&mut response).unwrap();
        let text = String::from_utf8_lossy(&response);
        assert!(text.contains("200 OK"), "{text}");
        assert!(text.ends_with("ok"), "{text}");
        server.join().unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[test]
    fn pipe_front_forwards_http_to_local_wptserve() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let read = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..read]);
            assert!(request.starts_with("GET /js/builtins/Math.max.html "));
            assert!(request
                .to_ascii_lowercase()
                .contains(&format!("host: web-platform.test:{port}")));
            let body = b"ok";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        let pipe =
            std::env::temp_dir().join(format!("compass-wpt-front-{}.pipe", std::process::id()));
        let _ = std::fs::remove_file(&pipe);
        start_wpt_pipe_front(&pipe, port).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if pipe.exists()
                && std::fs::metadata(&pipe)
                    .map(|metadata| metadata.file_type().is_fifo())
                    .unwrap_or(false)
            {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            std::fs::metadata(&pipe).unwrap().file_type().is_fifo(),
            "pipe front is not a named pipe"
        );
        let mut writer = OpenOptions::new().write(true).open(&pipe).unwrap();
        writer
            .write_all(
                format!(
                    "GET /js/builtins/Math.max.html HTTP/1.1\r\nHost: web-platform.test:{port}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        drop(writer);
        let mut reader = OpenOptions::new().read(true).open(&pipe).unwrap();
        let mut response = Vec::new();
        reader.read_to_end(&mut response).unwrap();
        let text = String::from_utf8_lossy(&response);
        assert!(text.contains("200 OK"), "{text}");
        assert!(text.ends_with("ok"), "{text}");
        server.join().unwrap();
        let _ = std::fs::remove_file(&pipe);
    }

    #[test]
    fn pipe_front_forwards_to_the_host_port() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let read = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..read]);
            assert!(request.starts_with("GET /fetch/api/basic/status.h2.any.html "));
            let body = b"h2";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        let pipe = std::env::temp_dir().join(format!(
            "compass-wpt-front-port-{}.pipe",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&pipe);
        start_wpt_pipe_front(&pipe, 8000).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if pipe.exists()
                && std::fs::metadata(&pipe)
                    .map(|metadata| metadata.file_type().is_fifo())
                    .unwrap_or(false)
            {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let mut writer = OpenOptions::new().write(true).open(&pipe).unwrap();
        writer
            .write_all(
                format!(
                    "GET /fetch/api/basic/status.h2.any.html HTTP/1.1\r\nHost: web-platform.test:{port}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        drop(writer);
        let mut reader = OpenOptions::new().read(true).open(&pipe).unwrap();
        let mut response = Vec::new();
        reader.read_to_end(&mut response).unwrap();
        let text = String::from_utf8_lossy(&response);
        assert!(text.contains("200 OK"), "{text}");
        assert!(text.ends_with("h2"), "{text}");
        server.join().unwrap();
        let _ = std::fs::remove_file(&pipe);
    }

    fn http_request(method: &str, path: &str, body: &str) -> Vec<u8> {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn read_http_response(stream: &mut TcpStream) -> String {
        let mut conn = BufferedConn::new(stream.try_clone().unwrap());
        String::from_utf8(conn.read_http_message().unwrap()).unwrap()
    }

    #[test]
    fn rewrites_every_navigate_on_a_keepalive_connection() {
        let socket =
            std::env::temp_dir().join(format!("compass-wpt-keepalive-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded_clone = recorded.clone();
        let server = thread::spawn(move || {
            let (mut unix, _) = listener.accept().unwrap();
            let mut conn = BufferedConn::new(unix.try_clone().unwrap());
            for _ in 0..2 {
                let request = conn.read_http_message().unwrap();
                recorded_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request).into_owned());
                unix.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .unwrap();
                unix.flush().unwrap();
            }
        });

        let tcp_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let bridge_port = tcp_listener.local_addr().unwrap().port();
        let socket_for_bridge = socket.clone();
        let bridge = thread::spawn(move || {
            let (stream, _) = tcp_listener.accept().unwrap();
            forward_connection(
                stream,
                &socket_for_bridge,
                Some((std::path::Path::new("/tmp/compass-wpt.sock"), "unix")),
                8000,
            )
            .unwrap();
        });

        let mut client = TcpStream::connect(("127.0.0.1", bridge_port)).unwrap();
        let first = r#"{"url":"http://web-platform.test:8000/testharness_runner.html"}"#;
        client
            .write_all(&http_request("POST", "/session/abc/url", first))
            .unwrap();
        let first_response = read_http_response(&mut client);
        assert!(first_response.contains("200 OK"), "{first_response}");

        let second = r#"{"url":"http://web-platform.test:8000/js/builtins/Math.max.html"}"#;
        client
            .write_all(&http_request("POST", "/session/abc/url", second))
            .unwrap();
        let second_response = read_http_response(&mut client);
        assert!(second_response.contains("200 OK"), "{second_response}");
        drop(client);

        server.join().unwrap();
        bridge.join().unwrap();
        let seen = recorded.lock().unwrap().clone();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(
            seen[0].contains(
                "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/testharness_runner.html"
            ),
            "{}",
            seen[0]
        );
        assert!(
            seen[1].contains(
                "http::unix//web-platform.test:8000/tmp/compass-wpt.sock/js/builtins/Math.max.html"
            ),
            "{}",
            seen[1]
        );
        assert!(
            !seen[1]
                .contains("\"url\":\"http://web-platform.test:8000/js/builtins/Math.max.html\""),
            "{}",
            seen[1]
        );
        let _ = std::fs::remove_file(&socket);
    }
}
