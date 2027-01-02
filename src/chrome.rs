/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass window chrome: command bar, toolbar, document frame, policy
//! inspector, and status. Policy switches stay live. The document stays first.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use rigging::egui;
use rigging::{ChromeCommand, ChromeView, HostChrome, Policy};

use crate::config::CompassConfig;
use crate::history::{self, HistoryEntry};
use crate::search::resolve_address_bar;
use crate::source::{fetch_view_source, hover_chrome};

const ADDRESS_ID: &str = "compass-address";
const INSPECTOR_WIDTH: f32 = 268.0;

/// Window chrome owned by the Compass window.
pub struct CompassChrome {
    location: String,
    location_dirty: bool,
    hover: String,
    sticky_host: bool,
    inspector_open: bool,
    focus_address: bool,
    source_open: bool,
    source_url: String,
    source_body: String,
    source_error: String,
    source_rx: Option<Receiver<Result<(String, String), String>>>,
    config_path: Option<PathBuf>,
    chrome_by_stored: HashMap<String, String>,
    last_view_url: String,
    data_dir: Option<PathBuf>,
    history: Vec<HistoryEntry>,
    download_seen: u64,
    download: Option<DownloadSave>,
    download_note: String,
}

struct DownloadSave {
    pending: rigging::PendingDownload,
    directory: PathBuf,
    filename: String,
    error: String,
    saved: Option<PathBuf>,
}

impl CompassChrome {
    pub fn new(start_url: impl Into<String>) -> Self {
        Self::with_config(start_url, CompassConfig::default(), None, None)
    }

    pub fn with_config(
        start_url: impl Into<String>,
        config: CompassConfig,
        config_path: Option<PathBuf>,
        data_dir: Option<PathBuf>,
    ) -> Self {
        let start_url = start_url.into();
        let history = data_dir
            .as_ref()
            .map(|dir| history::load(dir))
            .unwrap_or_default();
        Self {
            location: start_url.clone(),
            location_dirty: false,
            hover: String::new(),
            sticky_host: config.transport.sticky_host,
            inspector_open: false,
            focus_address: false,
            source_open: false,
            source_url: String::new(),
            source_body: String::new(),
            source_error: String::new(),
            source_rx: None,
            config_path,
            chrome_by_stored: HashMap::new(),
            last_view_url: start_url,
            data_dir,
            history,
            download_seen: 0,
            download: None,
            download_note: String::new(),
        }
    }

    fn poll_download(&mut self, ui: &egui::Ui) {
        let Some(pending) = rigging::pending_download() else {
            return;
        };
        if pending.id == self.download_seen {
            return;
        }
        self.download_seen = pending.id;
        self.download_note.clear();
        self.download = Some(DownloadSave {
            filename: pending.filename.clone(),
            directory: default_download_dir(),
            pending,
            error: String::new(),
            saved: None,
        });
        ui.ctx().request_repaint();
    }

    fn remember_visit(&mut self, view: &ChromeView) {
        let Some(report) = rigging::committed_load() else {
            return;
        };
        if report.stored_url.is_empty() || report.stored_url != view.url {
            return;
        }
        let before = self.history.clone();
        history::record(
            &mut self.history,
            HistoryEntry {
                chrome_url: report.chrome_url,
                stored_url: report.stored_url,
                title: if view.title.is_empty() {
                    "Untitled".into()
                } else {
                    view.title.clone()
                },
            },
        );
        if self.history != before {
            if let Some(dir) = &self.data_dir {
                let _ = history::save(dir, &self.history);
            }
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

    fn close_source(&mut self) {
        self.source_open = false;
        self.source_rx = None;
    }

    fn navigate(&mut self, commands: &mut Vec<ChromeCommand>) {
        let policy = rigging::current_policy().unwrap_or_else(Policy::compass);
        self.location = resolve_address_bar(&self.location, &policy);
        self.location_dirty = false;
        commands.push(ChromeCommand::Navigate(self.location.clone()));
    }

    fn apply_shortcuts(
        &mut self,
        ui: &egui::Ui,
        view: &ChromeView,
        commands: &mut Vec<ChromeCommand>,
    ) {
        let wants_keyboard = ui.ctx().egui_wants_keyboard_input();
        ui.input(|input| {
            let command = input.modifiers.command || input.modifiers.ctrl;
            if command && input.key_pressed(egui::Key::L) {
                self.focus_address = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::D) {
                self.focus_address = true;
            }
            if input.modifiers.alt && input.key_pressed(egui::Key::ArrowLeft) && view.can_go_back {
                commands.push(ChromeCommand::Back);
            }
            if input.modifiers.alt
                && input.key_pressed(egui::Key::ArrowRight)
                && view.can_go_forward
            {
                commands.push(ChromeCommand::Forward);
            }
            if (command && input.key_pressed(egui::Key::R)) || input.key_pressed(egui::Key::F5) {
                commands.push(ChromeCommand::Reload);
            }
            if command && input.key_pressed(egui::Key::T) {
                commands.push(ChromeCommand::NewTab);
            }
            if command && input.key_pressed(egui::Key::W) && view.tabs.len() > 1 {
                commands.push(ChromeCommand::CloseTab);
            }
            if command && input.key_pressed(egui::Key::Tab) && view.tabs.len() > 1 {
                let current = view.tabs.iter().position(|tab| tab.active).unwrap_or(0);
                let next = if input.modifiers.shift {
                    (current + view.tabs.len() - 1) % view.tabs.len()
                } else {
                    (current + 1) % view.tabs.len()
                };
                commands.push(ChromeCommand::SelectTab(next));
            }
            if input.key_pressed(egui::Key::Escape) && view.loading && !wants_keyboard {
                commands.push(ChromeCommand::Stop);
            }
            if command && input.key_pressed(egui::Key::U) {
                if self.source_open {
                    self.close_source();
                } else {
                    self.open_source();
                }
            }
            if (command && input.key_pressed(egui::Key::Comma)) || input.key_pressed(egui::Key::F10)
            {
                self.inspector_open = !self.inspector_open;
            }
            if input.key_pressed(egui::Key::Escape)
                && self.inspector_open
                && !view.loading
                && !wants_keyboard
            {
                self.inspector_open = false;
            }
        });
    }

    fn sync_view(&mut self, ui: &egui::Ui, view: &ChromeView) -> Policy {
        self.poll_source();
        if self.source_rx.is_some() {
            ui.ctx().request_repaint();
        }
        if self.last_view_url != view.url {
            self.last_view_url = view.url.clone();
            self.location_dirty = false;
            if self.source_open {
                self.close_source();
            }
        }
        let address = self.address_bar_url(view);
        if !self.location_dirty && self.location != address && !address.is_empty() {
            self.location = address;
        }
        if !view.loading {
            self.remember_visit(view);
        }
        let policy = rigging::current_policy().unwrap_or_else(Policy::compass);
        self.sticky_host = policy.sticky_host;
        self.hover = view.hover.clone();
        policy
    }
}

fn quiet_text(ui: &egui::Ui) -> egui::Color32 {
    ui.visuals().weak_text_color()
}

fn bar_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::NONE
        .fill(ui.visuals().panel_fill)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .stroke(egui::Stroke::new(
            1.0_f32,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
}

fn inspector_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::NONE
        .fill(ui.visuals().window_fill)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .stroke(egui::Stroke::new(
            1.0_f32,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
}

fn nav_button(ui: &mut egui::Ui, enabled: bool, label: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(label).corner_radius(6))
        .clicked()
}

fn policy_switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let desired = egui::vec2(36.0, 18.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, egui::Sense::click());
    if response.clicked() {
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, on);
        let radius = 0.5 * rect.height();
        let accent = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(0x00, 0x78, 0xd4)
        } else {
            egui::Color32::from_rgb(0x00, 0x67, 0xc0)
        };
        let fill = if on {
            accent
        } else if ui.visuals().dark_mode {
            egui::Color32::from_rgb(0x5a, 0x5a, 0x5a)
        } else {
            egui::Color32::from_rgb(0xc5, 0xc5, 0xc8)
        };
        ui.painter().rect(
            rect,
            radius,
            fill,
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let knob = egui::pos2(knob_x, rect.center().y);
        ui.painter()
            .circle_filled(knob, radius - 2.0, egui::Color32::WHITE);
    }
    response
}

fn policy_row(ui: &mut egui::Ui, name: &str, enabled: bool, hard_off: bool) -> Option<bool> {
    let mut on = enabled;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        if ui
            .add(egui::Label::new(name).sense(egui::Sense::click()))
            .clicked()
        {
            on = !on;
            changed = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if policy_switch(ui, on).clicked() {
                on = !on;
                changed = true;
            }
            let state = if on { "On" } else { "Off" };
            ui.label(egui::RichText::new(state).small().color(quiet_text(ui)));
        });
    });
    if hard_off && !on {
        ui.label(
            egui::RichText::new("Off stays off for this load path")
                .small()
                .color(quiet_text(ui)),
        );
    }
    if changed {
        Some(on)
    } else {
        None
    }
}

fn group_label(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(title).small().color(quiet_text(ui)));
}

impl CompassChrome {
    fn draw_command_bar(
        &mut self,
        ui: &mut egui::Ui,
        view: &ChromeView,
        policy: &Policy,
        commands: &mut Vec<ChromeCommand>,
    ) {
        egui::Panel::top("compass-chrome")
            .show_separator_line(false)
            .frame(bar_frame(ui))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let file = ui.button("File");
                    egui::Popup::menu(&file).show(|ui| {
                        ui.label(egui::RichText::new("File").small().color(quiet_text(ui)));
                        if ui.button("New tab").clicked() {
                            commands.push(ChromeCommand::NewTab);
                            ui.close();
                        }
                        if ui
                            .add_enabled(view.tabs.len() > 1, egui::Button::new("Close tab"))
                            .clicked()
                        {
                            commands.push(ChromeCommand::CloseTab);
                            ui.close();
                        }
                        if ui.button("Open location").clicked() {
                            self.focus_address = true;
                            ui.close();
                        }
                        if ui.button("Quit").clicked() {
                            commands.push(ChromeCommand::Quit);
                            ui.close();
                        }
                    });
                    let go = ui.button("Go");
                    egui::Popup::menu(&go).show(|ui| {
                        if ui
                            .add_enabled(view.can_go_back, egui::Button::new("Back"))
                            .clicked()
                        {
                            commands.push(ChromeCommand::Back);
                            ui.close();
                        }
                        if ui
                            .add_enabled(view.can_go_forward, egui::Button::new("Forward"))
                            .clicked()
                        {
                            commands.push(ChromeCommand::Forward);
                            ui.close();
                        }
                        if ui.button("Reload").clicked() {
                            commands.push(ChromeCommand::Reload);
                            ui.close();
                        }
                        if ui
                            .add_enabled(view.loading, egui::Button::new("Stop"))
                            .clicked()
                        {
                            commands.push(ChromeCommand::Stop);
                            ui.close();
                        }
                        if ui.button("New identity").clicked() {
                            commands.push(ChromeCommand::NewIdentity);
                            ui.close();
                        }
                        ui.separator();
                        ui.label("History");
                        if self.history.is_empty() {
                            ui.label("No visits yet");
                        }
                        for entry in self.history.iter().rev().take(20) {
                            let label = if entry.title.is_empty() {
                                entry.chrome_url.as_str()
                            } else {
                                entry.title.as_str()
                            };
                            if ui.button(label).clicked() {
                                commands.push(ChromeCommand::Navigate(entry.chrome_url.clone()));
                                ui.close();
                            }
                        }
                    });
                    let view_menu = ui.button("View");
                    egui::Popup::menu(&view_menu).show(|ui| {
                        let source_label = if self.source_open {
                            "Hide source"
                        } else {
                            "View source"
                        };
                        if ui.button(source_label).clicked() {
                            if self.source_open {
                                self.close_source();
                            } else {
                                self.open_source();
                            }
                            ui.close();
                        }
                        let inspector_label = if self.inspector_open {
                            "Hide policy"
                        } else {
                            "Policy inspector"
                        };
                        if ui.button(inspector_label).clicked() {
                            self.inspector_open = !self.inspector_open;
                            ui.close();
                        }
                    });
                    let policy_menu = ui.button("Policy");
                    egui::Popup::menu(&policy_menu).show(|ui| {
                        ui.label(
                            egui::RichText::new(status_line(policy))
                                .small()
                                .color(quiet_text(ui)),
                        );
                        ui.separator();
                        if ui.button("Open inspector").clicked() {
                            self.inspector_open = true;
                            ui.close();
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("Compass").small().color(quiet_text(ui)));
                    });
                });
                ui.add_space(4.0);
                self.draw_tabs(ui, view, commands);
                ui.add_space(4.0);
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
                    if view.loading && nav_button(ui, true, "Stop") {
                        commands.push(ChromeCommand::Stop);
                    }
                    ui.add_space(4.0);
                    let reserved = 84.0;
                    let address_id = egui::Id::new(ADDRESS_ID);
                    if self.focus_address {
                        ui.memory_mut(|memory| memory.request_focus(address_id));
                        self.focus_address = false;
                    }
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.location)
                            .id(address_id)
                            .desired_width((ui.available_width() - reserved).max(140.0))
                            .hint_text("Search DuckDuckGo or enter a URL")
                            .margin(egui::Margin::symmetric(10, 6))
                            .font(egui::TextStyle::Body),
                    );
                    if edit.changed() {
                        self.location_dirty = true;
                    }
                    let go =
                        edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if go {
                        self.navigate(commands);
                    }
                    let policy_label = if self.inspector_open {
                        "Hide"
                    } else {
                        "Policy"
                    };
                    if ui
                        .add(egui::Button::new(policy_label).corner_radius(6))
                        .clicked()
                    {
                        self.inspector_open = !self.inspector_open;
                    }
                });
            });
    }

    fn draw_tabs(
        &mut self,
        ui: &mut egui::Ui,
        view: &ChromeView,
        commands: &mut Vec<ChromeCommand>,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (index, tab) in view.tabs.iter().enumerate() {
                let label = if tab.title.is_empty() {
                    "New tab"
                } else {
                    tab.title.as_str()
                };
                let selected = tab.active;
                if ui
                    .add(egui::Button::new(label).selected(selected).corner_radius(6))
                    .clicked()
                    && !selected
                {
                    commands.push(ChromeCommand::SelectTab(index));
                }
                if view.tabs.len() > 1
                    && ui
                        .add(egui::Button::new("×").small().corner_radius(6))
                        .clicked()
                {
                    if !selected {
                        commands.push(ChromeCommand::SelectTab(index));
                    }
                    commands.push(ChromeCommand::CloseTab);
                }
            }
            if ui.button("New tab").clicked() {
                commands.push(ChromeCommand::NewTab);
            }
        });
    }

    fn draw_status(&mut self, ui: &mut egui::Ui, view: &ChromeView, policy: &Policy) {
        egui::Panel::bottom("compass-status")
            .exact_size(28.0)
            .show_separator_line(false)
            .frame(bar_frame(ui))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut line = status_line(policy);
                    if !self.download_note.is_empty() {
                        line.push_str(" · ");
                        line.push_str(&self.download_note);
                    }
                    if policy.tor {
                        line.push_str(" · ");
                        line.push_str(&tor_status_note());
                    }
                    ui.label(egui::RichText::new(line).small().color(quiet_text(ui)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !view.load_error.is_empty() {
                            ui.label(
                                egui::RichText::new(&view.load_error)
                                    .small()
                                    .color(ui.visuals().error_fg_color),
                            );
                        } else if !self.hover.is_empty() {
                            ui.label(egui::RichText::new(&self.hover).small());
                        }
                    });
                });
            });
    }

    fn draw_source(&mut self, ui: &mut egui::Ui) {
        if !self.source_open {
            return;
        }
        egui::Panel::bottom("compass-source")
            .exact_size(180.0)
            .show_separator_line(false)
            .frame(inspector_frame(ui))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Source").small().color(quiet_text(ui)));
                    ui.label(egui::RichText::new(&self.source_url).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.close_source();
                        }
                    });
                });
                if self.source_rx.is_some() {
                    ui.label("Loading source");
                } else if !self.source_error.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.source_error).color(ui.visuals().error_fg_color),
                    );
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.source_body)
                                .desired_width(ui.available_width())
                                .font(egui::TextStyle::Monospace),
                        );
                    });
                }
            });
    }

    fn draw_inspector(
        &mut self,
        ui: &mut egui::Ui,
        policy: &mut Policy,
        commands: &mut Vec<ChromeCommand>,
    ) {
        if !self.inspector_open {
            return;
        }
        egui::Panel::right("compass-policy")
            .exact_size(INSPECTOR_WIDTH)
            .show_separator_line(false)
            .frame(inspector_frame(ui))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Policy");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.inspector_open = false;
                        }
                    });
                });
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "A switch that is off stays off. HTTPS is refused, not rewritten.",
                        )
                        .small()
                        .color(quiet_text(ui)),
                    )
                    .wrap(),
                );
                egui::ScrollArea::vertical().show(ui, |ui| {
                    group_label(ui, "Local");
                    if let Some(on) = policy_row(ui, "File", policy.file, true) {
                        commands.push(ChromeCommand::SetProtocol {
                            name: "file".into(),
                            on,
                        });
                        policy.file = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "Unix", policy.unix, true) {
                        commands.push(ChromeCommand::SetEgress {
                            name: "unix".into(),
                            on,
                        });
                        policy.unix = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "Pipe", policy.pipe, true) {
                        commands.push(ChromeCommand::SetEgress {
                            name: "pipe".into(),
                            on,
                        });
                        policy.pipe = on;
                        self.persist_policy(policy);
                    }

                    group_label(ui, "Anonymous");
                    ui.label(
                        egui::RichText::new(tor_status_note())
                            .small()
                            .color(quiet_text(ui)),
                    );
                    if ui.button("New identity").clicked() {
                        commands.push(ChromeCommand::NewIdentity);
                    }
                    if let Some(on) = policy_row(ui, "Tor", policy.tor, true) {
                        commands.push(ChromeCommand::SetEgress {
                            name: "tor".into(),
                            on,
                        });
                        policy.tor = on;
                        self.persist_policy(policy);
                    }

                    group_label(ui, "Clearnet");
                    if let Some(on) = policy_row(ui, "TCP", policy.tcp, true) {
                        commands.push(ChromeCommand::SetTcp(on));
                        policy.tcp = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "UDP", policy.udp, true) {
                        commands.push(ChromeCommand::SetEgress {
                            name: "udp".into(),
                            on,
                        });
                        policy.udp = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "WebRTC", policy.webrtc, true) {
                        commands.push(ChromeCommand::SetEgress {
                            name: "webrtc".into(),
                            on,
                        });
                        policy.webrtc = on;
                        self.persist_policy(policy);
                    }

                    group_label(ui, "Protocols");
                    if let Some(on) = policy_row(ui, "HTTP", policy.http, true) {
                        commands.push(ChromeCommand::SetProtocol {
                            name: "http".into(),
                            on,
                        });
                        policy.http = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "HTTPS", policy.https, true) {
                        commands.push(ChromeCommand::SetProtocol {
                            name: "https".into(),
                            on,
                        });
                        policy.https = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "WS", policy.ws, true) {
                        commands.push(ChromeCommand::SetProtocol {
                            name: "ws".into(),
                            on,
                        });
                        policy.ws = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) = policy_row(ui, "WSS", policy.wss, true) {
                        commands.push(ChromeCommand::SetProtocol {
                            name: "wss".into(),
                            on,
                        });
                        policy.wss = on;
                        self.persist_policy(policy);
                    }

                    group_label(ui, "Security");
                    if let Some(on) =
                        policy_row(ui, "HTTPS secure session", policy.https_security, true)
                    {
                        commands.push(ChromeCommand::SetSecurity {
                            name: "https".into(),
                            on,
                        });
                        policy.https_security = on;
                        self.persist_policy(policy);
                    }
                    if let Some(on) =
                        policy_row(ui, "WSS secure session", policy.wss_security, true)
                    {
                        commands.push(ChromeCommand::SetSecurity {
                            name: "wss".into(),
                            on,
                        });
                        policy.wss_security = on;
                        self.persist_policy(policy);
                    }

                    group_label(ui, "Host");
                    if let Some(on) = policy_row(ui, "Sticky host", policy.sticky_host, false) {
                        self.sticky_host = on;
                        commands.push(ChromeCommand::SetStickyHost(on));
                        policy.sticky_host = on;
                        self.persist_policy(policy);
                    }
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Keeps a host on the egress first used")
                            .small()
                            .color(quiet_text(ui)),
                    );
                });
            });
    }

    fn draw_download(&mut self, ui: &mut egui::Ui, commands: &mut Vec<ChromeCommand>) {
        let Some(dialog) = self.download.as_mut() else {
            return;
        };
        let mut close = false;
        let mut open_saved = None;
        egui::Window::new("Save download")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.set_min_width(440.0);
                ui.label(format!(
                    "This file used {}. Choose where to save it.",
                    dialog.pending.egress
                ));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(dialog.directory.display().to_string())
                        .small()
                        .color(quiet_text(ui)),
                );
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked() {
                        if let Some(parent) = dialog.directory.parent() {
                            dialog.directory = parent.to_path_buf();
                            dialog.error.clear();
                        }
                    }
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for (name, path) in download_directories(&dialog.directory) {
                            if ui.button(name).clicked() {
                                dialog.directory = path;
                                dialog.error.clear();
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut dialog.filename);
                });
                if !dialog.error.is_empty() {
                    ui.label(
                        egui::RichText::new(&dialog.error)
                            .small()
                            .color(ui.visuals().error_fg_color),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if dialog.saved.is_none() && ui.button("Save").clicked() {
                        match save_download(dialog) {
                            Ok(path) => {
                                dialog.saved = Some(path);
                                dialog.error.clear();
                                self.download_note = "Download finished".into();
                                rigging::clear_pending_download();
                            }
                            Err(error) => dialog.error = error,
                        }
                    }
                    if let Some(path) = dialog.saved.as_ref() {
                        ui.label("Download finished");
                        if ui.button("Open").clicked() {
                            open_saved = Some(path.clone());
                        }
                    }
                    if ui
                        .button(if dialog.saved.is_some() {
                            "Close"
                        } else {
                            "Cancel"
                        })
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        if let Some(path) = open_saved {
            commands.push(ChromeCommand::Navigate(file_url_for_path(&path)));
            close = true;
        }
        if close {
            if self
                .download
                .as_ref()
                .is_some_and(|dialog| dialog.saved.is_none())
            {
                rigging::clear_pending_download();
            }
            self.download = None;
        }
    }
}

impl HostChrome for CompassChrome {
    fn toolbar_height(&self) -> f32 {
        if self.source_open {
            296.0
        } else {
            116.0
        }
    }

    fn draws_window_frame(&self) -> bool {
        true
    }

    fn draw(&mut self, ui: &mut egui::Ui, view: &ChromeView) -> Vec<ChromeCommand> {
        let policy = self.sync_view(ui, view);
        let mut commands = Vec::new();
        self.draw_command_bar(ui, view, &policy, &mut commands);
        commands
    }

    fn draw_frame(&mut self, ui: &mut egui::Ui, view: &ChromeView) -> Vec<ChromeCommand> {
        let mut policy = self.sync_view(ui, view);
        self.poll_download(ui);
        let mut commands = Vec::new();
        self.apply_shortcuts(ui, view, &mut commands);
        self.draw_command_bar(ui, view, &policy, &mut commands);
        self.draw_status(ui, view, &policy);
        self.draw_source(ui);
        self.draw_inspector(ui, &mut policy, &mut commands);
        self.draw_download(ui, &mut commands);
        commands
    }
}

fn default_download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
}

fn download_directories(directory: &std::path::Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                dirs.push((format!("{name}/"), path));
            }
        }
    }
    dirs.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
    });
    dirs
}

fn save_download(dialog: &DownloadSave) -> Result<PathBuf, String> {
    let name = dialog.filename.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err("Choose a file name without a path.".into());
    }
    std::fs::create_dir_all(&dialog.directory).map_err(|error| error.to_string())?;
    let path = dialog.directory.join(name);
    std::fs::write(&path, &dialog.pending.bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

fn file_url_for_path(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

/// Tor bootstrap, identity, and per-site isolation ids Rigging reports.
pub(crate) fn tor_status_note() -> String {
    let status = rigging::tor_status();
    let ready = if status.ready {
        "ready"
    } else if status.bootstrapped {
        "starting"
    } else {
        "idle"
    };
    if status.circuits.is_empty() {
        format!("Tor {ready} · identity {}", status.identity)
    } else {
        let circuits = status
            .circuits
            .iter()
            .map(|circuit| format!("{} {}", circuit.host, circuit.isolation))
            .collect::<Vec<_>>()
            .join(" · ");
        format!("Tor {ready} · identity {} · {circuits}", status.identity)
    }
}

/// Short status for the live policy. The address bar still names the egress used.
pub(crate) fn status_line(policy: &Policy) -> String {
    let egress = rigging::committed_load()
        .map(|load| load.egress)
        .filter(|egress| !egress.is_empty())
        .unwrap_or_else(|| {
            if policy.tcp {
                "tcp".into()
            } else if policy.tor {
                "tor".into()
            } else {
                "none".into()
            }
        });
    format!(
        "Using {} · TCP {} · sticky host {}",
        egress,
        on_off(policy.tcp),
        on_off(policy.sticky_host)
    )
}

/// Visible on/off marks for the transports Compass policy controls.
#[cfg_attr(not(test), allow(dead_code))]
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

#[cfg(test)]
pub(crate) fn normalize_location(input: &str) -> String {
    resolve_address_bar(input, &Policy::compass())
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
    fn a_search_query_is_not_turned_into_a_host() {
        assert_eq!(
            normalize_location("privacy"),
            format!("{}html/?q=privacy", crate::search::DUCKDUCKGO_ONION)
        );
        assert!(!normalize_location("privacy").starts_with("https://privacy"));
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
    fn inspector_starts_closed() {
        let chrome = CompassChrome::new("about:blank");
        assert!(!chrome.inspector_open);
        assert!(chrome.draws_window_frame());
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

    #[test]
    fn status_line_names_tcp_off_and_sticky_host() {
        let line = status_line(&Policy::compass());
        assert!(line.contains("TCP off"));
        assert!(line.contains("sticky host on"));
    }

    #[test]
    fn tor_status_note_names_identity_without_a_client_ip() {
        let note = tor_status_note();
        assert!(note.starts_with("Tor "));
        assert!(note.contains("identity"));
        assert!(!note.contains("127.0.0.1"));
    }
}
