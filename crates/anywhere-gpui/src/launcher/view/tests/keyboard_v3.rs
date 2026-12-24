use super::*;
use crate::launcher::home_tools::{HomeOverlay, HomeRegion};

#[gpui_kit::test]
fn v3_k01_ime_composition_wins_over_content_mode_and_shortcuts(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Content;
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        let bounds = window.find("launcher-search-input-slot").bounds();
        let textarea = view.read(cx).content_input().clone();
        let compose = |text: &str, window: &mut Window, cx: &mut gpui_kit::App| {
            let handler = gpui_kit::ElementInputHandler::new(bounds, textarea.clone());
            let mut ime = gpui_kit::test::TestInput::new(handler, window);
            let len = text.len();
            ime.compose_text(None, text, Some(len..len), cx);
            assert!(ime.marked_text_range(cx).is_some());
        };

        compose("niha", window, cx);
        assert!(view.update(cx, |view, cx| view.focused_editor_is_composing(window, cx)));
        window.press("enter", cx);
        assert_eq!(view.read(cx).input_mode, InputMode::Content);

        compose("zhong", window, cx);
        assert!(view.update(cx, |view, cx| view.focused_editor_is_composing(window, cx)));
        window.press("escape", cx);
        assert_eq!(view.read(cx).input_mode, InputMode::Content);

        compose("wen", window, cx);
        assert!(view.update(cx, |view, cx| view.focused_editor_is_composing(window, cx)));
        window.press("f6", cx);
        assert_eq!(view.read(cx).screen, Screen::Launcher);
    });
}

#[gpui_kit::test]
fn v3_k02_k03_quick_tools_keyboard_reorder_f2_f3_and_typing_return(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Search;
        view.home_state.current.compact = false;
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        window.press("tab", cx);
        assert!(view.read(cx).quick_tool_region_active());
        assert_eq!(
            view.read(cx).home_state.active_tool_id.as_deref(),
            Some("files")
        );

        // Shift+Right reorders pinned item and updates array order.
        window.press("shift-right", cx);
        assert_eq!(
            view.read(cx).home_state.current.tool_ids[..2],
            ["clip".to_owned(), "files".to_owned()]
        );

        // F2 opens EditPins, Esc closes back cleanly.
        window.press("f2", cx);
        assert!(matches!(
            view.read(cx).home_state.overlay,
            HomeOverlay::EditPins { .. }
        ));
        window.press("escape", cx);
        assert_eq!(view.read(cx).home_state.overlay, HomeOverlay::None);

        // F3 opens AllTools, Esc closes back cleanly.
        window.press("f3", cx);
        assert!(matches!(
            view.read(cx).home_state.overlay,
            HomeOverlay::AllTools { .. }
        ));
        window.press("escape", cx);
        assert_eq!(view.read(cx).home_state.overlay, HomeOverlay::None);

        // Re-focus QuickTools (note Esc above kept QuickTools since overlay opened from there),
        // then Esc from QuickTools returns focus to SearchInput.
        window.press("escape", cx);
        assert_eq!(view.read(cx).home_state.region, HomeRegion::SearchInput);

        // Focus QuickTools again, then typing a character forwards focus back to SearchInput.
        window.press("tab", cx);
        assert_eq!(view.read(cx).home_state.region, HomeRegion::QuickTools);
        window.press("h", cx);
        assert_eq!(view.read(cx).home_state.region, HomeRegion::SearchInput);
        assert!(view.update(cx, |view, cx| view.active_editor_focused(window, cx)));
    });
}

#[gpui_kit::test]
fn v3_k04_k05_quick_index_and_tool_page_tab_focus_traversal(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Search;
        view.home_state.current.compact = false;
        view.model.rows = (0..5)
            .map(|i| file_row(&format!("recent-{i}"), &format!("File {i}")))
            .collect();
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        // Cmd/Ctrl+5 is outside the 4 rendered Home slots, so selection must stay on 0.
        window.press(&primary_shortcut("5"), cx);
        assert_eq!(view.read(cx).model.selection_id(), Some("recent-0"));

        // Cmd/Ctrl+2 selects the second rendered slot ("recent-1").
        window.press(&primary_shortcut("2"), cx);
        assert_eq!(view.read(cx).model.selection_id(), Some("recent-1"));

        // BrowserWorkbench Tab no longer cycles modes directly.
        view.update(cx, |view, cx| {
            view.screen = Screen::BrowserWorkbench;
            cx.notify();
        });
        let initial_mode = view.read(cx).browser.model.mode;
        window.press("tab", cx);
        assert_eq!(view.read(cx).browser.model.mode, initial_mode);
    });
}

#[gpui_kit::test]
fn v3_k06_file_search_v3_shell_footer_and_esc_anchor(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Search;
        view.home_state.region = HomeRegion::QuickTools;
        view.home_state.active_tool_id = Some("files".to_owned());
        view.capture_home_return_anchor(Some("files".to_owned()));
        view.open_screen(Screen::FileSearch, window, cx);
        view.model.rows = vec![file_row("f1", "report.pdf")].into();
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(874.), px(606.)));
        assert!(window.try_find("file-search-footer").is_some());
        window.press("escape", cx);
        assert_eq!(view.read(cx).screen, Screen::Launcher);
        assert_eq!(view.read(cx).home_state.region, HomeRegion::QuickTools);
    });
}

#[gpui_kit::test]
fn v3_settings_14_ime_composing_protects_all_settings_inputs_from_escape(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(view.open_settings(window, cx));
        view.settings_editor.model.selected = SettingsCategory::Search;
        view.settings_editor.bulk_editor = Some("file-search-roots");
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(922.), px(660.)));
    render_and_update(cx, window, |window, cx| {
        let roots_input = view
            .read(cx)
            .settings_editor
            .controls()
            .file_roots_input
            .clone();
        roots_input.update(cx, |input, cx| input.focus(window, cx));
    });
    render_and_update(cx, window, |window, cx| {
        let bounds = gpui_kit::Bounds::default();
        let roots_input = view
            .read(cx)
            .settings_editor
            .controls()
            .file_roots_input
            .clone();
        let handler = gpui_kit::ElementInputHandler::new(bounds, roots_input);
        let mut ime = gpui_kit::test::TestInput::new(handler, window);
        ime.compose_text(None, "niha", Some(4..4), cx);
        assert!(ime.marked_text_range(cx).is_some());
        assert!(
            view.update(cx, |view, cx| view.focused_editor_is_composing(window, cx)),
            "Settings TextareaState must report IME composing"
        );
        window.press("escape", cx);
        assert_eq!(
            view.read(cx).screen,
            Screen::Settings,
            "Escape during Settings IME composition must not close Settings"
        );
    });

    // Also test Settings InputState (quick_add) and Shortcuts action_input IME protection.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        let quick_add = view.settings_editor.controls().quick_add_inputs[0].clone();
        quick_add.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        let bounds = window.find("file-search-roots-quick-add").bounds();
        let quick_add = view.read(cx).settings_editor.controls().quick_add_inputs[0].clone();
        let handler = gpui_kit::ElementInputHandler::new(bounds, quick_add);
        let mut ime = gpui_kit::test::TestInput::new(handler, window);
        ime.compose_text(None, "zhong", Some(5..5), cx);
        assert!(
            view.update(cx, |view, cx| view.focused_editor_is_composing(window, cx)),
            "Settings InputState must report IME composing"
        );
        window.press("escape", cx);
        assert_eq!(view.read(cx).screen, Screen::Settings);
    });
}
