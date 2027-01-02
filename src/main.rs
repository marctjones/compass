/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass browser. The window starts with TCP off.

use std::path::PathBuf;

use clap::Parser;
use compass::browser::{run, LaunchOptions};
use compass::config::CompassConfig;
use compass::privacy::PrivacyManager;

/// Privacy-focused browser. TCP starts off. Ordinary pages leave through Tor.
#[derive(Debug, Parser)]
#[command(name = "compass", version, about)]
struct Cli {
    /// URL to open. Defaults to the DuckDuckGo homepage.
    url: Option<String>,

    /// Path to a Compass TOML config file
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Print privacy defaults and exit
    #[arg(long)]
    status: bool,

    /// Start with TCP on
    #[arg(long)]
    tcp: bool,

    /// Start with TCP and Tor both off
    #[arg(long)]
    closed: bool,

    /// Start with sticky host off
    #[arg(long)]
    sticky_off: bool,

    /// Run without a visible window
    #[arg(long)]
    headless: bool,

    /// Write a screenshot and exit after the page paints
    #[arg(long, value_name = "PATH")]
    screenshot: Option<PathBuf>,

    /// Write the load report
    #[arg(long, value_name = "PATH")]
    report: Option<PathBuf>,

    /// Live control socket for an open window
    #[arg(long, value_name = "PATH")]
    control_socket: Option<PathBuf>,

    /// Unix socket path where Rigging serves WebDriver HTTP
    #[arg(long, value_name = "PATH")]
    webdriver_socket: Option<PathBuf>,

    /// Extra PEM roots for TLS. Ordinary browsing leaves this unset.
    #[arg(long, value_name = "PATH")]
    certificate_path: Option<PathBuf>,

    /// Accept the presented TLS certificate. Test runners use this.
    #[arg(long)]
    ignore_certificate_errors: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let config_path = cli
        .config
        .clone()
        .unwrap_or_else(CompassConfig::default_path);
    let config = match &cli.config {
        Some(path) => CompassConfig::load(path)?,
        None => CompassConfig::load_or_default(&config_path)?,
    };

    if cli.status {
        let privacy = PrivacyManager::new(config.privacy);
        println!("{}", privacy.status_report());
        return Ok(());
    }

    let tcp = if cli.closed {
        Some(false)
    } else if cli.tcp {
        Some(true)
    } else {
        None
    };
    let tor = if cli.closed { Some(false) } else { None };
    let sticky_host = if cli.sticky_off { Some(false) } else { None };
    let mut options = LaunchOptions {
        url: String::new(),
        headless: cli.headless || cli.screenshot.is_some(),
        screenshot: cli.screenshot,
        report: cli.report,
        control_socket: cli.control_socket,
        webdriver_socket: cli.webdriver_socket.clone(),
        certificate_path: cli.certificate_path,
        ignore_certificate_errors: cli.ignore_certificate_errors,
        tcp,
        tor,
        sticky_host,
        config_path: Some(config_path),
    };
    let policy = compass::browser::compass_policy(&config, &options);
    options.url = cli.url.unwrap_or_else(|| {
        if cli.webdriver_socket.is_some() {
            "about:blank".into()
        } else {
            compass::search::homepage_url(&policy)
        }
    });
    run(config, options)
}
