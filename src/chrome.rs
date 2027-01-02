/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass toolbar: URL bar, back, forward, reload, egress, protocol, and
//! security switches, sticky host, view-source, load errors, and a readout of
//! the current policy.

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

    fn persist_policy(&self, policy: &Policy) {
        let Some(path) = &self.config_path else {
            return;
        };
        let mut config = CompassConfig::load_or_default(path).unwrap_or_default();
        config.transport.tcp = policy.tcp;
        config.transport.tor = policy.tor;
        config.transport.udp = policy.udp;
        config.transport.file = policy.file;
        config.transport.unix = policy.unix;
        config.transport.pipe = policy.pipe;
        config.transport.webrtc = policy.webrtc;
        config.transport.sticky_host = policy.sticky_host;
        config.protocol.http = policy.http;
        config.protocol.https = policy.https;
        config.protocol.ws = policy.ws;
        config.protocol.wss = policy.wss;
        config.security.https = policy.https_security;
        config.security.wss = policy.wss_security;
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

fn accent(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        egui::Color32::from_rgb(0x00, 0x78, 0xd4)
    } else {
        egui::Color32::from_rgb(0x00, 0x67, 0xc0)
    }
}

fn quiet_text(ui: &egui::Ui) -> egui::Color32 {
    ui.visuals().weak_text_color()
}

fn nav_button(ui: &mut egui::Ui, enabled: bool, label: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(label).corner_radius(6))
        .clicked()
}

fn primary_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
            .fill(accent(ui))
            .corner_radius(6),
    )
    .clicked()
}

fn toggle(ui: &mut egui::Ui, enabled: bool, name: &str) -> Option<bool> {
    let label = if enabled {
        format!("{name} on")
    } else {
        format!("{name} off")
    };
    let fill = if enabled {
        accent(ui)
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    let text = if enabled {
        egui::Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let response = ui.add(
        egui::Button::new(egui::RichText::new(label).color(text))
            .fill(fill)
            .corner_radius(12)
            .min_size(egui::vec2(0.0, 24.0)),
    );
    if response.clicked() {
        Some(!enabled)
    } else {
        None
    }
}

fn group(ui: &mut egui::Ui, title: &str, add_toggles: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .small()
                        .color(quiet_text(ui)),
                );
                add_toggles(ui);
            });
        });
}

impl HostChrome for CompassChrome {
    fn toolbar_height(&self) -> f32 {
        if self.source_open {
            430.0
        } else {
            196.0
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
        let mut policy = rigging::current_policy().unwrap_or_else(Policy::compass);
        self.sticky_host = policy.sticky_host;

        let mut commands = Vec::new();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if nav_button(ui, view.can_go_back, "Back") {
                commands.push(ChromeCommand::Back);
            }
            if nav_button(ui, view.can_go_forward, "Forward") {
                commands.push(ChromeCommand::Forward);
            }
            if nav_button(ui, true, "Reload") {
                commands.push(ChromeCommand::Reload);
            }

            ui.add_space(4.0);
            let reserved = 196.0;
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.location)
                    .desired_width((ui.available_width() - reserved).max(140.0))
                    .hint_text("Search or enter a URL")
                    .margin(egui::Margin::symmetric(10, 6))
                    .font(egui::TextStyle::Body),
            );
            if edit.changed() {
                self.location_dirty = true;
            }
            let go = primary_button(ui, "Go")
                || (edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if go {
                self.location = normalize_location(&self.location);
                self.location_dirty = false;
                commands.push(ChromeCommand::Navigate(self.location.clone()));
            }

            if toggle(ui, self.sticky_host, "Sticky").is_some() {
                let sticky = !self.sticky_host;
                self.sticky_host = sticky;
                commands.push(ChromeCommand::SetStickyHost(sticky));
                policy.sticky_host = sticky;
                self.persist_policy(&policy);
            }

            let source_label = if self.source_open { "Source on" } else { "Source" };
            if ui
                .add(egui::Button::new(source_label).corner_radius(6))
                .clicked()
            {
                if self.source_open {
                    self.source_open = false;
                    self.source_rx = None;
                } else {
                    self.open_source();
                }
            }
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            group(ui, "Egress", |ui| {
                if let Some(on) = toggle(ui, policy.file, "File") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "file".into(),
                        on,
                    });
                    policy.file = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.tor, "Tor") {
                    commands.push(ChromeCommand::SetEgress {
                        name: "tor".into(),
                        on,
                    });
                    policy.tor = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.unix, "Unix") {
                    commands.push(ChromeCommand::SetEgress {
                        name: "unix".into(),
                        on,
                    });
                    policy.unix = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.pipe, "pipe") {
                    commands.push(ChromeCommand::SetEgress {
                        name: "pipe".into(),
                        on,
                    });
                    policy.pipe = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.tcp, "TCP") {
                    commands.push(ChromeCommand::SetTcp(on));
                    policy.tcp = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.udp, "UDP") {
                    commands.push(ChromeCommand::SetEgress {
                        name: "udp".into(),
                        on,
                    });
                    policy.udp = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.webrtc, "WebRTC") {
                    commands.push(ChromeCommand::SetEgress {
                        name: "webrtc".into(),
                        on,
                    });
                    policy.webrtc = on;
                    self.persist_policy(&policy);
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            group(ui, "Protocol", |ui| {
                if let Some(on) = toggle(ui, policy.http, "http") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "http".into(),
                        on,
                    });
                    policy.http = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.https, "https") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "https".into(),
                        on,
                    });
                    policy.https = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.ws, "ws") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "ws".into(),
                        on,
                    });
                    policy.ws = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.wss, "wss") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "wss".into(),
                        on,
                    });
                    policy.wss = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.file, "file") {
                    commands.push(ChromeCommand::SetProtocol {
                        name: "file".into(),
                        on,
                    });
                    policy.file = on;
                    self.persist_policy(&policy);
                }
            });
            group(ui, "Security", |ui| {
                if let Some(on) = toggle(ui, policy.https_security, "https") {
                    commands.push(ChromeCommand::SetSecurity {
                        name: "https".into(),
                        on,
                    });
                    policy.https_security = on;
                    self.persist_policy(&policy);
                }
                if let Some(on) = toggle(ui, policy.wss_security, "wss") {
                    commands.push(ChromeCommand::SetSecurity {
                        name: "wss".into(),
                        on,
                    });
                    policy.wss_security = on;
                    self.persist_policy(&policy);
                }
            });
        });

        self.hover = view.hover.clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Hover").small().color(quiet_text(ui)));
            if !self.hover.is_empty() {
                ui.label(egui::RichText::new(&self.hover).small());
            }
        });
        ui.label(
            egui::RichText::new(transport_readout(&policy))
                .small()
                .color(quiet_text(ui)),
        );
        if !view.load_error.is_empty() {
            ui.label(
                egui::RichText::new(&view.load_error).color(ui.visuals().error_fg_color),
            );
        }

        if self.source_open {
            ui.add_space(8.0);
            ui.separator();
            ui.label(
                egui::RichText::new(format!("view-source: {}", self.source_url))
                    .small()
                    .color(quiet_text(ui)),
            );
            if self.source_rx.is_some() {
                ui.label("Loading source");
            } else if !self.source_error.is_empty() {
                ui.label(
                    egui::RichText::new(&self.source_error).color(ui.visuals().error_fg_color),
                );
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
        "file {}  Tor {}  Unix {}  pipe {}  TCP {}  UDP {}  WebRTC {}  http {}  https {}  ws {}  wss {}  https security {}  wss security {}",
        on_off(policy.file),
        on_off(policy.tor),
        on_off(policy.unix),
        on_off(policy.pipe),
        on_off(policy.tcp),
        on_off(policy.udp),
        on_off(policy.webrtc),
        on_off(policy.http),
        on_off(policy.https),
        on_off(policy.ws),
        on_off(policy.wss),
        on_off(policy.https_security),
        on_off(policy.wss_security),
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
            "file on  Tor on  Unix on  pipe off  TCP off  UDP off  WebRTC off  http on  https on  ws on  wss on  https security on  wss security on"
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
        policy.https = false;
        policy.https_security = false;
        assert_eq!(
            transport_readout(&policy),
            "file off  Tor off  Unix off  pipe on  TCP on  UDP on  WebRTC on  http on  https off  ws on  wss on  https security off  wss security on"
        );
        policy.tcp = false;
        assert!(transport_readout(&policy).contains("TCP off"));
        assert!(!transport_readout(&policy).contains("TCP on"));
    }
}
