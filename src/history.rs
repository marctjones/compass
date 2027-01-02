/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Visited documents kept on this machine across Compass launches.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const HISTORY_LIMIT: usize = 200;

/// One committed document visit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Chrome spelling, including the egress actually used.
    pub chrome_url: String,
    /// Stored URL the page loaded.
    pub stored_url: String,
    /// Title shown in the history list.
    pub title: String,
}

/// Default directory for Compass history and Servo cookie storage.
pub fn default_data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("compass")
}

fn history_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.json")
}

/// Load visits from `data_dir`. A missing or unreadable file is an empty list.
pub fn load(data_dir: &Path) -> Vec<HistoryEntry> {
    let Ok(bytes) = std::fs::read(history_path(data_dir)) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Write visits to `data_dir`.
pub fn save(data_dir: &Path, entries: &[HistoryEntry]) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let bytes = serde_json::to_vec_pretty(entries).unwrap_or_else(|_| b"[]".to_vec());
    std::fs::write(history_path(data_dir), bytes)
}

/// Remove the history file.
pub fn clear(data_dir: &Path) {
    let _ = std::fs::remove_file(history_path(data_dir));
}

/// Remove persisted cookies written by Servo.
pub fn clear_cookies(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join("cookie_jar.json"));
}

/// Record a visit, newest last. `about:blank` is not a visit.
pub fn record(entries: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    if entry.stored_url.is_empty()
        || entry.stored_url == "about:blank"
        || entry.chrome_url == "about:blank"
    {
        return;
    }
    if entries
        .last()
        .is_some_and(|last| last.stored_url == entry.stored_url)
    {
        if let Some(last) = entries.last_mut() {
            last.title = entry.title;
            last.chrome_url = entry.chrome_url;
        }
        return;
    }
    entries.push(entry);
    if entries.len() > HISTORY_LIMIT {
        let extra = entries.len() - HISTORY_LIMIT;
        entries.drain(0..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_blank_is_not_recorded() {
        let mut entries = Vec::new();
        record(
            &mut entries,
            HistoryEntry {
                chrome_url: "about:blank".into(),
                stored_url: "about:blank".into(),
                title: "blank".into(),
            },
        );
        assert!(entries.is_empty());
    }

    #[test]
    fn history_round_trips_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut entries = Vec::new();
        record(
            &mut entries,
            HistoryEntry {
                chrome_url: "file:///tmp/page-a.html".into(),
                stored_url: "file:///tmp/page-a.html".into(),
                title: "Page A".into(),
            },
        );
        save(dir.path(), &entries).unwrap();
        assert_eq!(load(dir.path()), entries);
        clear(dir.path());
        assert!(load(dir.path()).is_empty());
    }
}
