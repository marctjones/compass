/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Open a Compass window through Rigging. Networking stays in Rigging.

use std::path::PathBuf;

use rigging::embed::{BrowserBuilder, BrowserConfig};
use rigging::Policy;

use crate::chrome::CompassChrome;
use crate::config::CompassConfig;

/// Launch options for the Compass window.
#[derive(Debug, Clone)]
pub struct LaunchOptions {
    pub url: String,
    pub headless: bool,
    pub screenshot: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub control_socket: Option<PathBuf>,
    pub webdriver_socket: Option<PathBuf>,
    pub certificate_path: Option<PathBuf>,
    pub ignore_certificate_errors: bool,
    pub tcp: Option<bool>,
    pub tor: Option<bool>,
    pub sticky_host: Option<bool>,
    pub config_path: Option<PathBuf>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            url: crate::search::homepage_url(&Policy::compass()),
            headless: false,
            screenshot: None,
            report: None,
            control_socket: None,
            webdriver_socket: None,
            certificate_path: None,
            ignore_certificate_errors: false,
            tcp: None,
            tor: None,
            sticky_host: None,
            config_path: None,
        }
    }
}

/// Compass policy: TCP starts off, Tor starts on, UDP and WebRTC stay off.
pub fn compass_policy(config: &CompassConfig, options: &LaunchOptions) -> Policy {
    let mut policy = Policy::compass();
    policy.tcp = options.tcp.unwrap_or(config.transport.tcp);
    policy.tor = options.tor.unwrap_or(config.transport.tor);
    policy.udp = config.transport.udp;
    policy.webrtc = config.transport.webrtc;
    policy.file = config.transport.file;
    policy.unix = config.transport.unix;
    policy.pipe = config.transport.pipe;
    policy.sticky_host = options.sticky_host.unwrap_or(config.transport.sticky_host);
    policy.http = config.protocol.http;
    policy.https = config.protocol.https;
    policy.ws = config.protocol.ws;
    policy.wss = config.protocol.wss;
    policy.https_security = config.security.https;
    policy.wss_security = config.security.wss;
    policy
}

/// Open the Compass window and block until it closes.
pub fn run(config: CompassConfig, options: LaunchOptions) -> anyhow::Result<()> {
    let policy = compass_policy(&config, &options);
    let data_dir = crate::history::default_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let homepage = if options.webdriver_socket.is_some() {
        "about:blank".to_string()
    } else {
        crate::search::homepage_url(&policy)
    };
    let mut browser = BrowserConfig::new(&options.url)
        .with_title("Compass")
        .with_size(config.window.width, config.window.height)
        .with_homepage(&homepage)
        .with_policy(policy)
        .with_config_dir(&data_dir)
        .with_fingerprint_resistance(config.privacy.fingerprint_resistance)
        .with_block_third_party_cookies(config.privacy.block_third_party_cookies);

    if config.privacy.fingerprint_resistance {
        if let Some(user_agent) = crate::privacy::PrivacyManager::new(config.privacy.clone())
            .get_fingerprint_resistance_settings()
            .get_user_agent()
        {
            browser = browser.with_user_agent(user_agent);
        }
    }

    if options.headless || options.screenshot.is_some() {
        browser = browser.with_headless(true);
    }
    if let Some(path) = &options.screenshot {
        browser = browser.with_screenshot(path);
    }
    if let Some(path) = &options.webdriver_socket {
        browser = browser.with_webdriver_socket(path);
    }
    if let Some(path) = &options.certificate_path {
        browser = browser.with_certificate_path(path);
    }
    if options.ignore_certificate_errors {
        browser = browser.with_ignore_certificate_errors(true);
    }

    let mut builder =
        BrowserBuilder::new()
            .config(browser)
            .host_chrome(Box::new(CompassChrome::with_config(
                options.url.clone(),
                config.clone(),
                options.config_path.clone(),
                Some(data_dir.clone()),
            )));
    if let Some(path) = options.control_socket.clone() {
        builder = builder.control_socket(path);
    }

    builder
        .run()
        .map_err(|error| anyhow::anyhow!("browser failed: {error}"))?;

    if config.privacy.clear_history_on_exit {
        crate::history::clear(&data_dir);
    }
    if config.privacy.clear_cookies_on_exit {
        crate::history::clear_cookies(&data_dir);
    }

    let counts = rigging::egress_counts();
    let title = options
        .screenshot
        .as_ref()
        .and_then(|path| {
            let title_path = path.with_file_name(format!(
                "{}.title",
                path.file_name()
                    .map(|name| name.to_string_lossy())
                    .unwrap_or_default()
            ));
            std::fs::read_to_string(title_path).ok()
        })
        .unwrap_or_default();
    let report_load = rigging::committed_load();
    let egress = report_load
        .as_ref()
        .map(|load| load.egress.as_str())
        .unwrap_or("");
    let stored = report_load
        .as_ref()
        .map(|load| load.stored_url.replace(' ', "_"))
        .unwrap_or_default();
    let chrome = report_load
        .as_ref()
        .map(|load| load.chrome_url.replace(' ', "_"))
        .unwrap_or_default();
    let line = format!(
        "tcp={} tor={} unix={} file={} pipe={} udp={} egress={} chrome={} stored={} title={} screenshot={}",
        counts.tcp,
        counts.tor,
        counts.unix,
        counts.file,
        counts.pipe,
        counts.udp,
        egress,
        chrome,
        stored,
        title.trim().replace(' ', "_"),
        options
            .screenshot
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    );
    if options.screenshot.is_some() || options.report.is_some() {
        println!("{line}");
    }
    if let Some(report) = options.report {
        std::fs::write(report, format!("{line}\n"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CompassConfig;

    #[test]
    fn window_starts_with_tcp_off_and_tor_on() {
        let config = CompassConfig::default();
        let policy = compass_policy(&config, &LaunchOptions::default());
        assert!(!policy.tcp);
        assert!(policy.tor);
        assert!(!policy.udp);
        assert!(!policy.webrtc);
        assert!(policy.sticky_host);
        assert!(!policy.pipe);
        assert!(policy.http);
        assert!(policy.https);
        assert!(policy.ws);
        assert!(policy.wss);
        assert!(policy.https_security);
        assert!(policy.wss_security);
    }

    #[test]
    fn tcp_flag_turns_tcp_on_and_leaves_tor_on() {
        let config = CompassConfig::default();
        let options = LaunchOptions {
            tcp: Some(true),
            ..LaunchOptions::default()
        };
        let policy = compass_policy(&config, &options);
        assert!(policy.tcp);
        assert!(policy.tor);
    }

    #[test]
    fn closed_flag_turns_tcp_and_tor_off() {
        let config = CompassConfig::default();
        let options = LaunchOptions {
            tcp: Some(false),
            tor: Some(false),
            ..LaunchOptions::default()
        };
        let policy = compass_policy(&config, &options);
        assert!(!policy.tcp);
        assert!(!policy.tor);
        assert!(policy.sticky_host);
    }

    #[test]
    fn sticky_host_can_start_off() {
        let config = CompassConfig::default();
        let options = LaunchOptions {
            sticky_host: Some(false),
            ..LaunchOptions::default()
        };
        let policy = compass_policy(&config, &options);
        assert!(!policy.sticky_host);
        assert!(!policy.tcp);
    }

    #[test]
    fn process_config_can_leave_only_tcp_on() {
        let config = CompassConfig::from_str(
            r#"
            [transport]
            tcp = true
            tor = false
            udp = false
            file = false
            unix = false
            "#,
        )
        .unwrap();
        let policy = compass_policy(&config, &LaunchOptions::default());
        assert!(policy.tcp);
        assert!(!policy.tor);
        assert!(!policy.unix);
        assert!(!policy.file);
        assert!(!policy.pipe);
        assert!(!policy.udp);
        assert!(!policy.webrtc);
        let defaults = CompassConfig::default();
        assert!(!defaults.transport.tcp);
        assert!(defaults.transport.tor);
        assert!(defaults.transport.file);
        assert!(defaults.transport.unix);
        assert!(!defaults.transport.pipe);
    }

    #[test]
    fn process_config_can_leave_only_unix_on() {
        let config = CompassConfig::from_str(
            r#"
            [transport]
            tcp = false
            tor = false
            udp = false
            file = false
            unix = true
            "#,
        )
        .unwrap();
        let policy = compass_policy(&config, &LaunchOptions::default());
        assert!(!policy.tcp);
        assert!(!policy.tor);
        assert!(policy.unix);
        assert!(!policy.file);
        assert!(!policy.pipe);
        assert!(!policy.udp);
        assert!(!policy.webrtc);
        let defaults = CompassConfig::default();
        assert!(!defaults.transport.tcp);
        assert!(defaults.transport.tor);
        assert!(defaults.transport.file);
        assert!(defaults.transport.unix);
        assert!(!defaults.transport.pipe);
    }

    #[test]
    fn process_config_can_leave_only_pipe_on() {
        let config = CompassConfig::from_str(
            r#"
            [transport]
            tcp = false
            tor = false
            udp = false
            file = false
            unix = false
            pipe = true
            "#,
        )
        .unwrap();
        let policy = compass_policy(&config, &LaunchOptions::default());
        assert!(!policy.tcp);
        assert!(!policy.tor);
        assert!(!policy.unix);
        assert!(!policy.file);
        assert!(policy.pipe);
        assert!(!policy.udp);
        assert!(!policy.webrtc);
        let defaults = CompassConfig::default();
        assert!(!defaults.transport.tcp);
        assert!(defaults.transport.tor);
        assert!(defaults.transport.file);
        assert!(defaults.transport.unix);
        assert!(!defaults.transport.pipe);
    }
}
