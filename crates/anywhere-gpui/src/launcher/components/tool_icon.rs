//! Unified cross-platform monochrome line icon mapping shared by tool strips,
//! navigation, and action descriptors.
use gpui_kit::{assets::IconName, component::Icon, px, Hsla, Styled as _};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ToolIconKind {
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
    CurrentApp,
    AllTools,
}

impl ToolIconKind {
    /// Returns the unified Lucide icon name used identically on both macOS and Windows.
    pub const fn icon_name(self) -> IconName {
        match self {
            Self::Files => IconName::Folder,
            Self::Clipboard => IconName::ClipboardList,
            Self::ClipboardShelf => IconName::PanelsTopLeft,
            Self::Browser => IconName::Globe,
            Self::Json => IconName::Braces,
            Self::History => IconName::RotateCcwClock,
            Self::TextPad => IconName::NotebookPen,
            Self::TextTransform => IconName::CaseSensitive,
            Self::Snippets => IconName::CodeXml,
            Self::Tasks => IconName::SquareTerminal,
            Self::Packages => IconName::Blocks,
            Self::Settings => IconName::Settings,
            Self::CurrentApp => IconName::AppWindow,
            Self::AllTools => IconName::LayoutGrid,
        }
    }

    pub fn from_tool_id(id: &str) -> Self {
        match id {
            "files" => Self::Files,
            "clip" => Self::Clipboard,
            "shelf" => Self::ClipboardShelf,
            "browser" => Self::Browser,
            "json" => Self::Json,
            "history" => Self::History,
            "text" => Self::TextPad,
            "transform" => Self::TextTransform,
            "snips" => Self::Snippets,
            "tasks" => Self::Tasks,
            "packages" => Self::Packages,
            "settings" => Self::Settings,
            "current" => Self::CurrentApp,
            "all" => Self::AllTools,
            _ => Self::BlocksFallback,
        }
    }

    #[allow(non_upper_case_globals)]
    const BlocksFallback: Self = Self::Packages;
}

#[allow(dead_code)]
pub fn tool_icon(kind: ToolIconKind, size: f32, color: Hsla) -> Icon {
    Icon::new(kind.icon_name()).size(px(size)).text_color(color)
}
