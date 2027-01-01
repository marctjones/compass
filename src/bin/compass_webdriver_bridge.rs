/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! WebDriver HTTP front for Compass. Forwards `127.0.0.1:<port>` to the
//! Compass Unix socket and leaves Compass browsing TCP under Compass policy.

use compass::wpt_bridge::{parse_bridge_args, run_bridge};

fn main() {
    env_logger::init();
    let launch = match parse_bridge_args(std::env::args()) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    if let Err(error) = run_bridge(&launch) {
        eprintln!("bridge failed: {error}");
        std::process::exit(1);
    }
}
