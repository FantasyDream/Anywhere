//! Pure state and projection model for launcher home quick tools, pin editing,
//! and return anchors. Components emit `ToolIntent` without executing Core.
use crate::host::HomePreferences;
use crate::l10n::{self, Locale};
use crate::launcher::components::ToolIconKind;
use std::collections::HashSet;

pub const ALL_TOOLS_SLOT_ID: &str = "all";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HomeToolKind {
    Files,
    Clipboard,
    ClipboardShelf,
    Browser,
    Json,
    History,
    TextPad,
    TextTransform,
    Snippets,
    Tasks,
    Packages,
    Settings,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HomeTool {
    pub id: String,
    pub title: String,
    pub icon: ToolIconKind,
    pub kind: HomeToolKind,
    pub available: bool,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HomeRegion {
    #[default]
    SearchInput,
    QuickTools,
    Results,
    ScopeBar,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReturnAnchor {
    pub query: String,
    pub selected_scope: Option<String>,
    pub selected_row_id: Option<String>,
    pub scroll_offset_y: f32,
    pub region: HomeRegion,
    pub tool_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolSourceChoice {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SourceChoiceKind {
    #[default]
    Command,
    Candidate {
        session_id: anywhere_protocol::SessionId,
        revision: anywhere_protocol::Revision,
    },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum HomeOverlay {
    #[default]
    None,
    EditPins {
        origin_tool: String,
        selected_index: usize,
    },
    AllTools {
        selected_index: usize,
    },
    SourceChoice {
        tool_id: String,
        options: Vec<ToolSourceChoice>,
        selected: usize,
        kind: SourceChoiceKind,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolIntent {
    NavigateHost(String),
    ChooseSource { tool_id: String, source_id: String },
    OpenAllTools,
    OpenEditPins { origin_tool: String },
    TogglePin(String),
    MovePin { tool_id: String, delta: isize },
    ResetDefaultPins,
    ToggleCompact,
}

#[derive(Clone, Debug)]
pub struct HomeState {
    pub region: HomeRegion,
    pub active_tool_id: Option<String>,
    pub return_anchor: Option<ReturnAnchor>,
    pub overlay: HomeOverlay,
    pub last_saved: HomePreferences,
    pub current: HomePreferences,
    pub pending_version: u64,
    pub saved_version: u64,
    pub in_flight_version: Option<u64>,
    pub pending_resolve_seq: u64,
    pub save_error: Option<String>,
}

impl Default for HomeState {
    fn default() -> Self {
        let defaults = HomePreferences::default();
        Self {
            region: HomeRegion::SearchInput,
            active_tool_id: None,
            return_anchor: None,
            overlay: HomeOverlay::None,
            last_saved: defaults.clone(),
            current: defaults,
            pending_version: 0,
            saved_version: 0,
            in_flight_version: None,
            pending_resolve_seq: 0,
            save_error: None,
        }
    }
}

impl HomeState {
    pub fn sync_loaded(&mut self, loaded: HomePreferences) {
        let sanitized = loaded.sanitized();
        self.last_saved = sanitized.clone();
        if self.in_flight_version.is_none() && self.pending_version == self.saved_version {
            self.current = sanitized;
        }
    }

    pub fn visible_tool_slots<'a>(&'a self, catalog: &'a [HomeTool]) -> Vec<HomeTool> {
        let mut seen = HashSet::new();
        let mut slots = Vec::with_capacity(self.current.tool_ids.len());
        for id in &self.current.tool_ids {
            if !seen.insert(id.as_str()) {
                continue;
            }
            if let Some(tool) = catalog.iter().find(|tool| tool.id == *id) {
                slots.push(tool.clone());
            } else {
                slots.push(HomeTool {
                    id: id.clone(),
                    title: id.clone(),
                    icon: ToolIconKind::from_tool_id(id),
                    kind: HomeToolKind::Packages,
                    available: false,
                    unavailable_reason: Some("Unknown tool".to_owned()),
                });
            }
        }
        slots
    }

    pub fn toggle_pin(&mut self, id: &str) -> Result<bool, &'static str> {
        if let Some(pos) = self.current.tool_ids.iter().position(|item| item == id) {
            let next_focus = self.next_focus_id_after_remove(pos);
            self.current.tool_ids.remove(pos);
            if self.active_tool_id.as_deref() == Some(id) {
                self.active_tool_id = Some(next_focus);
            }
            self.bump_version();
            return Ok(false);
        }
        if self.current.tool_ids.len() >= crate::host::MAX_PINNED_HOME_TOOLS {
            return Err("max_pinned_tools_reached");
        }
        if !known_home_tool_id(id) {
            return Err("unknown_tool_id");
        }
        self.current.tool_ids.push(id.to_owned());
        self.bump_version();
        Ok(true)
    }

    pub fn move_pin(&mut self, id: &str, delta: isize) -> bool {
        let Some(pos) = self.current.tool_ids.iter().position(|item| item == id) else {
            return false;
        };
        let target = pos as isize + delta;
        if target < 0 || target as usize >= self.current.tool_ids.len() {
            return false;
        }
        self.current.tool_ids.swap(pos, target as usize);
        if self.active_tool_id.as_deref() == Some(id) {
            self.active_tool_id = Some(id.to_owned());
        }
        self.bump_version();
        true
    }

    pub fn reset_default_pins(&mut self) {
        let compact = self.current.compact;
        self.current = HomePreferences::default();
        self.current.compact = compact;
        self.bump_version();
    }

    pub fn set_compact(&mut self, compact: bool) {
        if self.current.compact != compact {
            self.current.compact = compact;
            self.bump_version();
        }
    }

    pub fn next_focus_id_after_remove(&self, removed_index: usize) -> String {
        if removed_index + 1 < self.current.tool_ids.len() {
            self.current.tool_ids[removed_index + 1].clone()
        } else if removed_index > 0 && !self.current.tool_ids.is_empty() {
            self.current.tool_ids[removed_index - 1].clone()
        } else {
            ALL_TOOLS_SLOT_ID.to_owned()
        }
    }

    fn bump_version(&mut self) {
        self.pending_version = self.pending_version.wrapping_add(1);
        self.save_error = None;
    }

    pub fn begin_save(&mut self) -> Option<(u64, HomePreferences)> {
        if self.in_flight_version.is_some() || self.pending_version == self.saved_version {
            return None;
        }
        let version = self.pending_version;
        self.in_flight_version = Some(version);
        Some((version, self.current.clone()))
    }

    pub fn finish_save_ok(&mut self, version: u64, saved: HomePreferences) -> bool {
        if self.in_flight_version == Some(version) {
            self.in_flight_version = None;
        }
        if version > self.saved_version {
            self.saved_version = version;
            self.last_saved = saved;
            self.save_error = None;
        }
        self.pending_version > self.saved_version
    }

    pub fn finish_save_err(&mut self, version: u64, error: String) -> bool {
        if self.in_flight_version == Some(version) {
            self.in_flight_version = None;
        }
        if self.pending_version == version {
            self.current = self.last_saved.clone();
            self.pending_version = self.saved_version;
            self.save_error = Some(error);
            false
        } else {
            self.save_error = Some(error);
            true
        }
    }
}

pub fn known_home_tool_id(id: &str) -> bool {
    matches!(
        id,
        "files"
            | "clip"
            | "shelf"
            | "browser"
            | "json"
            | "history"
            | "text"
            | "transform"
            | "snips"
            | "tasks"
            | "packages"
            | "settings"
    )
}

pub fn default_home_tool_catalog(locale: Locale) -> Vec<HomeTool> {
    vec![
        HomeTool {
            id: "files".into(),
            title: l10n::files(locale),
            icon: ToolIconKind::Files,
            kind: HomeToolKind::Files,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "clip".into(),
            title: l10n::clipboard(locale),
            icon: ToolIconKind::Clipboard,
            kind: HomeToolKind::Clipboard,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "browser".into(),
            title: l10n::browser_workbench(locale),
            icon: ToolIconKind::Browser,
            kind: HomeToolKind::Browser,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "json".into(),
            title: "JSON".into(),
            icon: ToolIconKind::Json,
            kind: HomeToolKind::Json,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "history".into(),
            title: l10n::app_history(locale),
            icon: ToolIconKind::History,
            kind: HomeToolKind::History,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "text".into(),
            title: l10n::text_pad_title(locale),
            icon: ToolIconKind::TextPad,
            kind: HomeToolKind::TextPad,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "transform".into(),
            title: if locale == Locale::Zh {
                "文本转换".to_owned()
            } else {
                "Text Transform".to_owned()
            },
            icon: ToolIconKind::TextTransform,
            kind: HomeToolKind::TextTransform,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "snips".into(),
            title: if locale == Locale::Zh {
                "代码片段".to_owned()
            } else {
                "Quick Snippets".to_owned()
            },
            icon: ToolIconKind::Snippets,
            kind: HomeToolKind::Snippets,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "shelf".into(),
            title: l10n::clipboard_shelf(locale),
            icon: ToolIconKind::ClipboardShelf,
            kind: HomeToolKind::ClipboardShelf,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "tasks".into(),
            title: l10n::running_tasks(locale),
            icon: ToolIconKind::Tasks,
            kind: HomeToolKind::Tasks,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "packages".into(),
            title: l10n::native_plugins(locale),
            icon: ToolIconKind::Packages,
            kind: HomeToolKind::Packages,
            available: true,
            unavailable_reason: None,
        },
        HomeTool {
            id: "settings".into(),
            title: l10n::settings(locale),
            icon: ToolIconKind::Settings,
            kind: HomeToolKind::Settings,
            available: true,
            unavailable_reason: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_state_enforces_pin_limits_dedup_reset_and_coalesced_save_versions() {
        let mut state = HomeState::default();
        assert_eq!(
            state.current.tool_ids,
            vec!["files", "clip", "browser", "json", "history"]
        );

        // Full (5 items) rejects adding another pin.
        assert_eq!(state.toggle_pin("text"), Err("max_pinned_tools_reached"));

        // Removing focuses next slot, then previous, then "all".
        state.active_tool_id = Some("clip".into());
        assert_eq!(state.toggle_pin("clip"), Ok(false));
        assert_eq!(state.active_tool_id.as_deref(), Some("browser"));

        // Re-order preserves focus ID.
        assert!(state.move_pin("browser", 1));
        assert_eq!(state.current.tool_ids[2], "browser");

        // Reset restores defaults while preserving compact mode.
        state.set_compact(true);
        state.reset_default_pins();
        assert!(state.current.compact);
        assert_eq!(
            state.current.tool_ids,
            vec!["files", "clip", "browser", "json", "history"]
        );

        // Coalesced save: while v1 is in-flight, v2 arrives; failure on v1 does not clobber v2.
        let (v1, p1) = state.begin_save().unwrap();
        assert!(state.begin_save().is_none());
        let _ = state.toggle_pin("files");
        let need_follow_up = state.finish_save_err(v1, "disk full".into());
        assert!(need_follow_up);
        assert_ne!(state.current.tool_ids, p1.tool_ids);

        // Failure with no newer edit rolls back to last_saved.
        let (v2, _) = state.begin_save().unwrap();
        assert!(!state.finish_save_err(v2, "disk full".into()));
        assert_eq!(state.current, state.last_saved);
    }
}
