/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass command-line entry point.
//!
//! Loads configuration and reports privacy defaults. Browser chrome, Rigging
//! embedding, and Tor UI are not started from this binary yet.

use clap::Parser;
use compass::config::CompassConfig;
use compass::privacy::PrivacyManager;
use std::path::PathBuf;

/// Privacy-focused browser (configuration and privacy status for now)
#[derive(Debug, Parser)]
#[command(name = "compass", version, about)]
struct Cli {
    /// Path to a Compass TOML config file
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    env_logger::init();

    let cli = Cli::parse();
    let config = match cli.config {
        Some(path) => CompassConfig::load(path)?,
        None => CompassConfig::load_or_default(CompassConfig::default_path())?,
    };

    let privacy = PrivacyManager::new(config.privacy);
    println!("{}", privacy.status_report());
    Ok(())
}
