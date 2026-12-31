//! Pure keyboard routing decisions evaluated before screen or widget side effects.
use super::*;
use crate::launcher::home_tools::HomeOverlay;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HomeOverlayKind {
    None,
    SourceChoice,
}

impl From<&HomeOverlay> for HomeOverlayKind {
    fn from(overlay: &HomeOverlay) -> Self {
        match overlay {
            HomeOverlay::None => Self::None,
            HomeOverlay::SourceChoice { .. } => Self::SourceChoice,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct KeyRoutingContext {
    pub screen: Screen,
    pub input_mode: InputMode,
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
    CycleScopeBar(isize),
    FocusPaneCycle(bool),
    DelegateToScreen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeyDecision {
    PassToEditor,
    PassToWidget,
    Consume,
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

    if ctx.preview_open {
        // Keep explicit button activation available when focus has left the editor.
        if (matches!(key, "enter" | "return") && (ctx.editor_focused || !unmodified))
            || (m.primary_only()
                && matches!(
                    key,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "k"
                ))
        {
            return KeyDecision::Consume;
        }
        return KeyDecision::Handle(KeyIntent::DelegateToScreen);
    }

    if m.primary_only()
        && matches!(key, "enter" | "return")
        && ctx.screen == Screen::Launcher
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
        && ctx.input_mode != InputMode::Content
    {
        if event.repeated {
            return KeyDecision::Consume;
        }
        return KeyDecision::Handle(KeyIntent::SwitchLauncherRootMode);
    }

    if !m.command && !m.control && !m.alt && key.eq_ignore_ascii_case("f6") {
        return KeyDecision::Handle(KeyIntent::FocusPaneCycle(m.shift));
    }

    if ctx.screen == Screen::Launcher
        && ctx.has_scope_bar
        && !ctx.root_navigation_open
        && !ctx.object_actions_active
        && ctx.editor_focused
        && key.eq_ignore_ascii_case("tab")
        && !m.command
        && !m.control
        && !m.alt
    {
        return KeyDecision::Handle(KeyIntent::CycleScopeBar(if m.shift { -1 } else { 1 }));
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
            return KeyDecision::Consume;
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
    fn tab_cycles_visible_scopes_without_taking_editor_navigation() {
        let mut ctx = base_ctx();
        ctx.has_scope_bar = true;
        let mut event = RoutedKeyEvent {
            key: "tab",
            modifiers: KeyModifiers::default(),
            repeated: false,
            character_input: false,
        };
        assert_eq!(
            route_key(ctx, event),
            KeyDecision::Handle(KeyIntent::CycleScopeBar(1))
        );
        event.modifiers.shift = true;
        assert_eq!(
            route_key(ctx, event),
            KeyDecision::Handle(KeyIntent::CycleScopeBar(-1))
        );
        event.modifiers.shift = false;
        for key in ["left", "right", "enter", "escape"] {
            event.key = key;
            assert_eq!(
                route_key(ctx, event),
                KeyDecision::Handle(KeyIntent::DelegateToScreen)
            );
        }
        event.key = "tab";
        ctx.editor_focused = false;
        assert_eq!(
            route_key(ctx, event),
            KeyDecision::Handle(KeyIntent::DelegateToScreen)
        );
    }
}
