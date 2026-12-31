//! Pure state model for launcher home overlays, return anchors, and regions.
use crate::host::HomePreferences;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HomeRegion {
    #[default]
    SearchInput,
    Results,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReturnAnchor {
    pub query: String,
    pub selected_scope: Option<String>,
    pub selected_row_id: Option<String>,
    pub scroll_offset_y: f32,
    pub region: HomeRegion,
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
    SourceChoice {
        tool_id: String,
        options: Vec<ToolSourceChoice>,
        selected: usize,
        kind: SourceChoiceKind,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolIntent {
    ChooseSource { tool_id: String, source_id: String },
}

#[derive(Clone, Debug, Default)]
pub struct HomeState {
    pub region: HomeRegion,
    pub expanded: bool,
    pub return_anchor: Option<ReturnAnchor>,
    pub overlay: HomeOverlay,
    pub current: HomePreferences,
    pub pending_resolve_seq: u64,
}

impl HomeState {
    pub fn sync_loaded(&mut self, loaded: HomePreferences) {
        self.current = loaded.sanitized();
    }
}
