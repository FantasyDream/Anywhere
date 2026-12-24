//! Pure keyboard routing decisions evaluated before screen or widget side effects.
use super::*;
use crate::launcher::home_tools::{HomeOverlay, HomeRegion};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HomeOverlayKind {
    None,
    EditPins,
    AllTools,
    SourceChoice,
}

impl From<&HomeOverlay> for HomeOverlayKind {
    fn from(overlay: &HomeOverlay) -> Self {
        match overlay {
            HomeOverlay::None => Self::None,
            HomeOverlay::EditPins { .. } => Self::EditPins,
            HomeOverlay::AllTools { .. } => Self::AllTools,
            HomeOverlay::SourceChoice { .. } => Self::SourceChoice,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct KeyRoutingContext {
    pub screen: Screen,
    pub input_mode: InputMode,
    pub home_tools_visible: bool,
    pub home_region: HomeRegion,
    pub home_overlay: HomeOverlayKind,
    pub root_navigation_open: bool,
    pub object_actions_active: bool,
    pub preview_open: bool,
    pub settings_modal_active: bool,
    pub recording_shortcut: bool,
    pub popup_menu_open: bool,
    pub editor_focused: bool,
    pub editor_composing: bool,
    pub has_scope_bar: bool,
    pub has_pinned_tool_active: bool,
    pub empty_action: Option<LauncherEmptyAction>,
    pub has_search_files_shortcut: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RoutedKeyEvent<'a> {
    pub key: &'a str,
    pub modifiers: KeyModifiers,
    pub repeated: bool,
    pub character_input: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeyIntent {
    SwitchLauncherRootMode,
    SearchFiles,
    ToggleQuickToolsFocus,
    MoveQuickTool(isize),
    ReorderQuickTool(isize),
    OpenActiveQuickTool,
    OpenEditPins,
    OpenAllTools,
    ReturnQuickToolsToEditor,
    ReturnQuickToolsToEditorForTyping,
    FocusScopeBar,
    CycleScopeBar(isize),
    ReturnScopeBarToEditor,
    FocusPaneCycle(bool),
    DelegateToScreen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeyDecision {
    PassToEditor,
    PassToWidget,
    ConsumeRepeat,
    Handle(KeyIntent),
}

pub(super) fn route_key(ctx: KeyRoutingContext, event: RoutedKeyEvent<'_>) -> KeyDecision {
    // IME composition always wins over shortcuts, Enter, Escape, Tab, and F6 across every screen.
    if ctx.editor_composing {
        return KeyDecision::PassToEditor;
    }
    if ctx.settings_modal_active || ctx.recording_shortcut {
        return KeyDecision::Handle(KeyIntent::DelegateToScreen);
    }
    if ctx.popup_menu_open {
        return KeyDecision::PassToWidget;
    }
    if ctx.home_overlay != HomeOverlayKind::None {
        return KeyDecision::Handle(KeyIntent::DelegateToScreen);
    }
    if ctx.screen == Screen::PluginWorkspace {
        return KeyDecision::Handle(KeyIntent::DelegateToScreen);
    }

    let key = event.key;
    let m = event.modifiers;
    let unmodified = !m.command && !m.control && !m.alt && !m.shift;

    if m.primary_only()
        && matches!(key, "enter" | "return")
        && ctx.screen == Screen::Launcher
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
        && ctx.input_mode != InputMode::Content
    {
        if event.repeated {
            return KeyDecision::ConsumeRepeat;
        }
        return KeyDecision::Handle(KeyIntent::SwitchLauncherRootMode);
    }

    if unmodified
        && ctx.screen == Screen::Launcher
        && ctx.home_tools_visible
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
    {
        if key.eq_ignore_ascii_case("f2") {
            return KeyDecision::Handle(KeyIntent::OpenEditPins);
        }
        if key.eq_ignore_ascii_case("f3") {
            return KeyDecision::Handle(KeyIntent::OpenAllTools);
        }
    }

    if !m.command && !m.control && !m.alt && key.eq_ignore_ascii_case("f6") {
        return KeyDecision::Handle(KeyIntent::FocusPaneCycle(m.shift));
    }

    if ctx.screen == Screen::Launcher
        && ctx.home_tools_visible
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
        && !ctx.preview_open
    {
        if key.eq_ignore_ascii_case("tab") && !m.command && !m.control && !m.alt {
            return KeyDecision::Handle(KeyIntent::ToggleQuickToolsFocus);
        }
        if ctx.home_region == HomeRegion::QuickTools {
            if event.character_input && !m.command && !m.control && !m.alt {
                return KeyDecision::Handle(KeyIntent::ReturnQuickToolsToEditorForTyping);
            }
            if m.shift && !m.command && !m.control && !m.alt && matches!(key, "left" | "right") {
                if !ctx.has_pinned_tool_active {
                    return KeyDecision::ConsumeRepeat;
                }
                let delta = if key == "left" { -1 } else { 1 };
                return KeyDecision::Handle(KeyIntent::ReorderQuickTool(delta));
            }
            if unmodified {
                match key {
                    "left" => return KeyDecision::Handle(KeyIntent::MoveQuickTool(-1)),
                    "right" => return KeyDecision::Handle(KeyIntent::MoveQuickTool(1)),
                    "enter" | "return" => {
                        if event.repeated {
                            return KeyDecision::ConsumeRepeat;
                        }
                        return KeyDecision::Handle(KeyIntent::OpenActiveQuickTool);
                    }
                    "escape" => return KeyDecision::Handle(KeyIntent::ReturnQuickToolsToEditor),
                    _ => {}
                }
            }
        }
    }

    if ctx.screen == Screen::Launcher
        && !ctx.home_tools_visible
        && ctx.has_scope_bar
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
    {
        if key.eq_ignore_ascii_case("tab") && !m.command && !m.control && !m.alt {
            if ctx.empty_action == Some(LauncherEmptyAction::SearchAllScopes) && !m.shift {
                return KeyDecision::Handle(KeyIntent::DelegateToScreen);
            }
            if ctx.home_region == HomeRegion::ScopeBar {
                return KeyDecision::Handle(KeyIntent::ReturnScopeBarToEditor);
            }
            if ctx.editor_focused {
                return KeyDecision::Handle(KeyIntent::FocusScopeBar);
            }
        }
        if ctx.home_region == HomeRegion::ScopeBar {
            if event.character_input && !m.command && !m.control && !m.alt {
                return KeyDecision::Handle(KeyIntent::ReturnQuickToolsToEditorForTyping);
            }
            if unmodified {
                match key {
                    "left" => return KeyDecision::Handle(KeyIntent::CycleScopeBar(-1)),
                    "right" => return KeyDecision::Handle(KeyIntent::CycleScopeBar(1)),
                    "escape" | "down" => {
                        return KeyDecision::Handle(KeyIntent::ReturnScopeBarToEditor);
                    }
                    _ => {}
                }
            }
        }
    }

    if ctx.screen == Screen::Launcher
        && matches!(key, "enter" | "return")
        && m.shift
        && !m.command
        && !m.control
        && !m.alt
        && ctx.editor_focused
        && ctx.has_search_files_shortcut
    {
        if event.repeated {
            return KeyDecision::ConsumeRepeat;
        }
        return KeyDecision::Handle(KeyIntent::SearchFiles);
    }

    if ctx.screen == Screen::Launcher
        && !ctx.object_actions_active
        && ctx.input_mode == InputMode::Content
        && unmodified
        && matches!(key, "up" | "down" | "enter" | "return")
        && ctx.editor_focused
    {
        return KeyDecision::Handle(KeyIntent::DelegateToScreen);
    }

    if event.character_input {
        return KeyDecision::PassToEditor;
    }

    KeyDecision::Handle(KeyIntent::DelegateToScreen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_ctx() -> KeyRoutingContext {
        KeyRoutingContext {
            screen: Screen::Launcher,
            input_mode: InputMode::Search,
            home_tools_visible: true,
            home_region: HomeRegion::SearchInput,
            home_overlay: HomeOverlayKind::None,
            root_navigation_open: false,
            object_actions_active: false,
            preview_open: false,
            settings_modal_active: false,
            recording_shortcut: false,
            popup_menu_open: false,
            editor_focused: true,
            editor_composing: false,
            has_scope_bar: false,
            has_pinned_tool_active: true,
            empty_action: None,
            has_search_files_shortcut: false,
        }
    }

    #[test]
    fn ime_composing_bypasses_content_mode_plugin_workspace_f6_and_shortcuts() {
        for screen in [
            Screen::Launcher,
            Screen::PluginWorkspace,
            Screen::FileSearch,
        ] {
            let mut ctx = base_ctx();
            ctx.screen = screen;
            ctx.input_mode = InputMode::Content;
            ctx.editor_composing = true;
            for key in ["enter", "escape", "up", "down", "tab", "f6", "space"] {
                let decision = route_key(
                    ctx,
                    RoutedKeyEvent {
                        key,
                        modifiers: KeyModifiers::default(),
                        repeated: false,
                        character_input: false,
                    },
                );
                assert_eq!(
                    decision,
                    KeyDecision::PassToEditor,
                    "screen={screen:?} key={key}"
                );
            }
        }
    }

    #[test]
    fn primary_enter_switches_launcher_root_mode_only_at_root() {
        let mut ctx = base_ctx();
        let m = KeyModifiers {
            command: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            modified: true,
            ..Default::default()
        };
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "enter",
                    modifiers: m,
                    repeated: false,
                    character_input: false,
                }
            ),
            KeyDecision::Handle(KeyIntent::SwitchLauncherRootMode)
        );
        ctx.screen = Screen::Clipboard;
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "enter",
                    modifiers: m,
                    repeated: false,
                    character_input: false,
                }
            ),
            KeyDecision::Handle(KeyIntent::DelegateToScreen)
        );
    }

    #[test]
    fn tab_focuses_quick_tools_and_left_right_or_shift_reorders_instead_of_cycling_scopes() {
        let mut ctx = base_ctx();
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "tab",
                    modifiers: KeyModifiers::default(),
                    repeated: false,
                    character_input: false,
                }
            ),
            KeyDecision::Handle(KeyIntent::ToggleQuickToolsFocus)
        );

        ctx.home_region = HomeRegion::QuickTools;
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "right",
                    modifiers: KeyModifiers::default(),
                    repeated: false,
                    character_input: false,
                }
            ),
            KeyDecision::Handle(KeyIntent::MoveQuickTool(1))
        );
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "left",
                    modifiers: KeyModifiers {
                        shift: true,
                        modified: true,
                        ..Default::default()
                    },
                    repeated: false,
                    character_input: false,
                }
            ),
            KeyDecision::Handle(KeyIntent::ReorderQuickTool(-1))
        );
        assert_eq!(
            route_key(
                ctx,
                RoutedKeyEvent {
                    key: "a",
                    modifiers: KeyModifiers::default(),
                    repeated: false,
                    character_input: true,
                }
            ),
            KeyDecision::Handle(KeyIntent::ReturnQuickToolsToEditorForTyping)
        );
    }
}
