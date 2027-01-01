/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass - Privacy-focused Web Browser
//!
//! Compass is a privacy-focused web browser. Servo is hosted through Rigging.
//! TCP starts off. Ordinary pages leave through in-process Tor in Rigging.
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                     Compass Browser                          │
//! ├─────────────────────────────────────────────────────────────┤
//! │                                                              │
//! │  ┌──────────────────┐         ┌──────────────────────────┐  │
//! │  │    Browser UI    │         │      Privacy Engine      │  │
//! │  │  (Servo-based)   │         │  - TCP switch            │  │
//! │  │                  │         │  - Transport via Rigging │  │
//! │  │  - Tab management│         │  - Fingerprint resist    │  │
//! │  │  - Navigation    │         │  - Cookie isolation      │  │
//! │  │  - Bookmarks     │         │                          │  │
//! │  └──────────────────┘         └──────────────────────────┘  │
//! │                                                              │
//! │  ┌──────────────────────────────────────────────────────┐   │
//! │  │                   Rigging Transport                   │   │
//! │  │    TCP | Unix Socket | Tor (in-process Arti)         │   │
//! │  └──────────────────────────────────────────────────────┘   │
//! │                                                              │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! # Features
//!
//! - **TCP switch**: The window starts with TCP off. Turning TCP on or off
//!   changes the already-open window.
//! - **Tor**: With TCP off, ordinary HTTP and HTTPS leave through Tor.
//!   `.onion` stays on Tor when TCP is on.
//! - **Privacy by Default**: Fingerprint resistance, cookie isolation
//! - **Servo Engine**: Hosted through Rigging

pub mod browser;
pub mod chrome;
pub mod config;
pub mod privacy;
pub mod source;
pub mod transport;
pub mod wpt_bridge;

pub use config::CompassConfig;
