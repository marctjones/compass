/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Compass toolbar: URL bar, back, reload, and the live TCP switch.

use rigging::egui;
use rigging::{ChromeCommand, ChromeView, HostChrome};

/// Toolbar state owned by the Compass window.
pub struct CompassChrome {
    location: String,
    location_dirty: bool,
}

impl CompassChrome {
    pub fn new(start_url: impl Into<String>) -> Self {
        Self {
            location: start_url.into(),
            location_dirty: false,
        }
    }
}

impl HostChrome for CompassChrome {
    fn toolbar_height(&self) -> f32 {
        52.0
    }

    fn draw(&mut self, ui: &mut egui::Ui, view: &ChromeView) -> Vec<ChromeCommand> {
        if !self.location_dirty && self.location != view.url && !view.url.is_empty() {
            self.location = view.url.clone();
        }

        let mut commands = Vec::new();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(view.can_go_back, egui::Button::new("Back"))
                .clicked()
            {
                commands.push(ChromeCommand::Back);
            }
            if ui.button("Reload").clicked() {
                commands.push(ChromeCommand::Reload);
            }

            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.location)
                    .desired_width(ui.available_width() - 160.0)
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
            let label = if tcp { "TCP on" } else { "TCP off" };
            if ui.checkbox(&mut tcp, label).changed() {
                commands.push(ChromeCommand::SetTcp(tcp));
            }
        });
        commands
    }
}

fn normalize_location(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}
