/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass toolbar: URL bar, back, forward, reload, TCP switch, sticky host,
//! view-source, and a readout of which transports the current policy has on or off.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use rigging::egui;
use rigging::{ChromeCommand, ChromeView, HostChrome, Policy};

use crate::config::CompassConfig;
use crate::source::{fetch_view_source, hover_chrome};

/// Toolbar state owned by the Compass window.
pub struct CompassChrome {
    location: String,
    location_dirty: bool,
    hover: String,
    sticky_host: bool,
    source_open: bool,
    source_url: String,
    source_body: String,
    source_error: String,
    source_rx: Option<Receiver<Result<(String, String), String>>>,
    config_path: Option<PathBuf>,
    chrome_by_stored: HashMap<String, String>,
}

impl CompassChrome {
    pub fn new(start_url: impl Into<String>) -> Self {
        Self::with_config(start_url, CompassConfig::default(), None)
    }

    pub fn with_config(
        start_url: impl Into<String>,
        config: CompassConfig,
        config_path: Option<PathBuf>,
    ) -> Self {
        Self {
            location: start_url.into(),
            location_dirty: false,
            hover: String::new(),
            sticky_host: config.transport.sticky_host,
            source_open: false,
            source_url: String::new(),
            source_body: String::new(),
            source_error: String::new(),
            source_rx: None,
            config_path,
            chrome_by_stored: HashMap::new(),
        }
    }

    fn remember_committed_chrome(&mut self) {
        if let Some(report) = rigging::committed_load() {
            if !report.stored_url.is_empty() && !report.chrome_url.is_empty() {
                self.chrome_by_stored
                    .insert(report.stored_url, report.chrome_url);
            }
        }
    }

    /// Address-bar spelling. Rigging fills `view.url` from the committed load.
    /// After Back, that report can lag, so Compass keeps the last chrome URL
    /// for each stored page.
    fn address_bar_url(&mut self, view: &ChromeView) -> String {
        self.remember_committed_chrome();
        if view.url.is_empty() {
            return String::new();
        }
        if let Some(chrome) = self.chrome_by_stored.get(&view.url) {
            return chrome.clone();
        }
        if view.url.contains("::")
            || view.url.starts_with("file:")
            || view.url.starts_with("about:")
            || view.url.starts_with("data:")
        {
            return view.url.clone();
        }
        hover_chrome(&view.url, &view.url).unwrap_or_else(|| view.url.clone())
    }

    fn persist_sticky(&self) {
        let Some(path) = &self.config_path else {
            return;
        };
        let mut config = CompassConfig::load_or_default(path).unwrap_or_default();
        config.transport.sticky_host = self.sticky_host;
        let _ = config.save(path);
    }

    fn poll_source(&mut self) {
        let Some(rx) = &self.source_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((url, body))) => {
                self.source_url = url;
                self.source_body = body;
                self.source_error.clear();
                self.source_rx = None;
            }
            Ok(Err(error)) => {
                self.source_error = error;
                self.source_rx = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.source_error = "view-source fetch stopped".into();
                self.source_rx = None;
            }
        }
    }

    fn open_source(&mut self) {
        self.source_open = true;
        self.source_body.clear();
        self.source_error.clear();
        self.source_url = self.location.clone();
        let chrome_url = self.source_url.clone();
        let (tx, rx) = mpsc::channel();
        self.source_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(fetch_view_source(&chrome_url));
        });
    }
}

impl HostChrome for CompassChrome {
    fn toolbar_height(&self) -> f32 {
        if self.source_open {
            332.0
        } else {
            148.0
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, view: &ChromeView) -> Vec<ChromeCommand> {
        self.poll_source();
        if self.source_rx.is_some() {
            ui.ctx().request_repaint();
        }
        let address = self.address_bar_url(view);
        if !self.location_dirty && self.location != address && !address.is_empty() {
            self.location = address;
        }
        let policy = rigging::current_policy().unwrap_or_else(Policy::compass);
        self.sticky_host = policy.sticky_host;

        let mut commands = Vec::new();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(view.can_go_back, egui::Button::new("Back"))
                .clicked()
            {
                commands.push(ChromeCommand::Back);
            }
            if ui
                .add_enabled(view.can_go_forward, egui::Button::new("Forward"))
                .clicked()
            {
                commands.push(ChromeCommand::Forward);
            }
            if ui.button("Reload").clicked() {
                commands.push(ChromeCommand::Reload);
            }

            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.location)
                    .desired_width((ui.available_width() - 340.0).max(120.0))
                    .hint_text("Enter a URL"),
            );
            if edit.changed() {
                self.location_dirty = true;
            }
            let go = ui.button("Go").clicked()
                || (edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if go {
                self.location = normalize_location(&self.location);
                self.location_dirty = false;
                commands.push(ChromeCommand::Navigate(self.location.clone()));
            }

            let mut tcp = view.tcp;
            let tcp_label = if tcp { "TCP on" } else { "TCP off" };
            if ui.checkbox(&mut tcp, tcp_label).changed() {
                commands.push(ChromeCommand::SetTcp(tcp));
            }

            let mut sticky = self.sticky_host;
            let sticky_label = if sticky { "Sticky on" } else { "Sticky off" };
            if ui.checkbox(&mut sticky, sticky_label).changed() {
                self.sticky_host = sticky;
                commands.push(ChromeCommand::SetStickyHost(sticky));
                self.persist_sticky();
            }

            if ui.button("Source").clicked() {
                if self.source_open {
                    self.source_open = false;
                    self.source_rx = None;
                } else {
                    self.open_source();
                }
            }
        });

        self.hover = view.hover.clone();
        ui.horizontal(|ui| {
            ui.label("Hover");
            if self.hover.is_empty() {
                ui.label("");
            } else {
                ui.label(&self.hover);
            }
        });
        ui.horizontal(|ui| {
            ui.label(transport_readout(&policy));
        });
        if !view.load_error.is_empty() {
            ui.horizontal(|ui| {
                ui.label(&view.load_error);
            });
        }

        if self.source_open {
            ui.separator();
            ui.label(format!("view-source: {}", self.source_url));
            if self.source_rx.is_some() {
                ui.label("Loading source");
            } else if !self.source_error.is_empty() {
                ui.label(&self.source_error);
            } else {
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.source_body)
                                .desired_width(ui.available_width())
                                .font(egui::TextStyle::Monospace),
                        );
                    });
            }
        }
        commands
    }
}

/// Visible on/off marks for the transports Compass policy controls.
pub(crate) fn transport_readout(policy: &Policy) -> String {
    format!(
        "file {}  Tor {}  Unix {}  pipe {}  TCP {}  UDP {}  WebRTC {}",
        on_off(policy.file),
        on_off(policy.tor),
        on_off(policy.unix),
        on_off(policy.pipe),
        on_off(policy.tcp),
        on_off(policy.udp),
        on_off(policy.webrtc),
    )
}

fn on_off(enabled: bool) -> &'static str {
    if enabled {
        "on"
    } else {
        "off"
    }
}

pub(crate) fn normalize_location(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rigging::Policy;

    #[test]
    fn bare_host_becomes_https() {
        assert_eq!(normalize_location("example.com"), "https://example.com");
    }

    #[test]
    fn colon_urls_pass_through() {
        assert_eq!(
            normalize_location("https::tor//example.com/"),
            "https::tor//example.com/"
        );
        assert_eq!(
            normalize_location("https+tor://example.com/"),
            "https+tor://example.com/"
        );
        assert_eq!(
            normalize_location("file:///tmp/page-a.html"),
            "file:///tmp/page-a.html"
        );
    }

    #[test]
    fn sticky_host_starts_on() {
        let chrome = CompassChrome::new("about:blank");
        assert!(chrome.sticky_host);
        let policy = Policy::compass();
        assert!(policy.sticky_host);
    }

    #[test]
    fn compass_readout_marks_tcp_off_and_tor_on() {
        let readout = transport_readout(&Policy::compass());
        assert_eq!(
            readout,
            "file on  Tor on  Unix on  pipe off  TCP off  UDP off  WebRTC off"
        );
    }

    #[test]
    fn readout_follows_each_policy_switch() {
        let mut policy = Policy::compass();
        policy.tcp = true;
        policy.tor = false;
        policy.file = false;
        policy.unix = false;
        policy.pipe = true;
        policy.udp = true;
        policy.webrtc = true;
        assert_eq!(
            transport_readout(&policy),
            "file off  Tor off  Unix off  pipe on  TCP on  UDP on  WebRTC on"
        );
        policy.tcp = false;
        assert!(transport_readout(&policy).contains("TCP off"));
        assert!(!transport_readout(&policy).contains("TCP on"));
    }
}
