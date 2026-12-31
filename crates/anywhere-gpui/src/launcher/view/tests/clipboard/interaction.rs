//! Clipboard History and Shelf navigation, rendering, and pointer actions.
use super::*;

#[gpui_kit::test]
fn shelf_copy_button_submits_once_at_minimum_width(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    // The displayed ID is synthetic. The empty, isolated store cannot write a payload.
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            directory.path().join("data"),
            plugins,
        ),
    )
    .unwrap();
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.live = Some(Arc::new(live));
        view.clipboard.model.apply(clipboard_snapshot(&[7, 42]));
        assert!(view.select_clipboard_item(42));
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(360.), px(360.)));
    update_window(cx, window, |window, cx| {
        assert!(window.try_find("clipboard-shelf-footer").is_none());
        let action = window.find("shelf-actions-42").bounds();
        assert!(action.right() <= window.viewport_size().width);
        assert!(window.try_find("shelf-actions-7").is_none());
        window.click("shelf-actions-42", cx);
        assert!(view.read(cx).clipboard.model.actions_open);
        assert_eq!(view.read(cx).clipboard.model.selected_id(), Some(42));
    });
}

#[gpui_kit::test]
fn shelf_command_arrows_reveal_the_selected_row(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.clipboard
            .model
            .apply(clipboard_snapshot(&(1..=30).collect::<Vec<_>>()));
        view.clipboard.model.browsing = true;
        view.clipboard.model.copied_item = Some(1);
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(480.), px(520.)));
    let command = KeyModifiers {
        command: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        modified: true,
        ..Default::default()
    };
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| view.handle_key("down", command, window, cx));
    });
    cx.run_until_parked();
    render_and_update(cx, window, |window, cx| {
        let view_state = view.read(cx);
        assert_eq!(view_state.clipboard.model.selected_id(), Some(30));
        assert!(view_state.clipboard.model.copied_item.is_none());
        assert!(
            ScrollHandles::base(&view_state.clipboard.controls.shelf_scroll)
                .offset()
                .y
                < px(0.)
        );
        view.update(cx, |view, cx| view.handle_key("up", command, window, cx));
    });
    cx.run_until_parked();
    render_and_update(cx, window, |_window, cx| {
        let view = view.read(cx);
        assert_eq!(view.clipboard.model.selected_id(), Some(1));
        assert_eq!(
            ScrollHandles::base(&view.clipboard.controls.shelf_scroll)
                .offset()
                .y,
            px(0.)
        );
    });
}

#[gpui_kit::test]
fn selecting_a_clipboard_row_restores_search_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_window(cx, window, |window, cx| {
        window.blur(cx);
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.clipboard.model.apply(clipboard_snapshot(&[17]));
            view.select_clipboard_row(Screen::ClipboardShelf, 0, 17, window, cx);
        });
    });
    cx.run_until_parked();
    update_window(cx, window, |window, cx| {
        assert!(view
            .read(cx)
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
    });
}

#[gpui_kit::test]
fn pointer_actions_keep_the_rendered_clipboard_item_identity(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for screen in [Screen::Clipboard, Screen::ClipboardShelf] {
        update_view_in_window(cx, window, &view, |view, cx, window| {
            view.screen = screen;
            view.clipboard.model.reset_selection();
            view.clipboard.model.apply(clipboard_snapshot(&[1, 2]));
            assert!(view.is_current_clipboard_row(screen, 0, 1));

            view.clipboard.model.apply(clipboard_snapshot(&[2, 1]));
            view.select_clipboard_row(screen, 0, 1, window, cx);
            assert_eq!(view.clipboard.model.selected_id(), None);
            assert!(!view.select_rendered_clipboard_item(screen, 0, 1));
            assert!(!view.select_rendered_clipboard_item(screen, 2, 1));
            assert!(view.select_rendered_clipboard_item(screen, 1, 1));
            assert_eq!(view.clipboard.model.selected_id(), Some(1));

            view.screen = Screen::Launcher;
            assert!(!view.select_rendered_clipboard_item(screen, 0, 2));
            assert_eq!(view.clipboard.model.selected_id(), Some(1));
        });
    }
}

#[gpui_kit::test]
fn clipboard_double_click_ignores_a_row_replaced_after_render(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_view(cx);
    for (screen, kind, row) in [
        (Screen::Clipboard, ViewKind::Main, "clipboard-item-1"),
        (
            Screen::ClipboardShelf,
            ViewKind::ClipboardShelf,
            "clipboard-shelf-item-1",
        ),
    ] {
        update_window(cx, window, |window, cx| {
            view.update(cx, |view, cx| {
                view.screen = screen;
                view.kind = kind;
                view.live = Some(live.clone());
                view.clipboard.model.reset_selection();
                view.clipboard.model.apply(clipboard_snapshot(&[1, 2]));
                cx.notify();
            });
            window.render_frame(cx);
            let position = window.find(row).bounds().center();

            let before = view.read(cx).clipboard.model.operation_generation;
            view.update(cx, |view, _| {
                view.clipboard.model.apply(clipboard_snapshot(&[2, 1]))
            });
            dispatch_pointer_click(window, cx, position, MouseButton::Left, 2);
            assert_eq!(view.read(cx).clipboard.model.operation_generation, before);
            assert_eq!(view.read(cx).clipboard.model.selected_id(), None);

            view.update(cx, |view, cx| {
                view.clipboard.model.apply(clipboard_snapshot(&[1, 2]));
                cx.notify();
            });
            window.render_frame(cx);
            dispatch_pointer_click(window, cx, position, MouseButton::Left, 2);
            assert_eq!(
                view.read(cx).clipboard.model.operation_generation,
                before + 1
            );
            assert_eq!(view.read(cx).clipboard.model.selected_id(), Some(1));
        });
    }
}

#[gpui_kit::test]
fn paging_clipboard_history_keeps_selection_within_the_active_filter(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::Clipboard;
        let mut snapshot = clipboard_snapshot(&[1, 2, 3, 4]);
        snapshot.items[1].kind = "image".to_owned();
        snapshot.items[3].kind = "image".to_owned();
        view.clipboard.model.apply(snapshot);
        view.clipboard
            .model
            .set_kind_filter(ClipboardKindFilter::Image);

        for _ in 0..3 {
            view.handle_key("pagedown", KeyModifiers::default(), window, cx);
        }
        assert_eq!(view.clipboard.model.selected_id(), Some(4));

        for _ in 0..3 {
            view.handle_key("pageup", KeyModifiers::default(), window, cx);
        }
        assert_eq!(view.clipboard.model.selected_id(), Some(2));

        view.clipboard
            .model
            .set_kind_filter(ClipboardKindFilter::File);
        view.handle_key("pagedown", KeyModifiers::default(), window, cx);
        assert_eq!(view.clipboard.model.selected_id(), None);
    });
}

#[test]
fn clipboard_confirmation_rejects_stale_or_loading_submissions() {
    let clear = ClipboardConfirmation::Clear;
    assert!(clipboard_confirmation_is_submittable(
        false,
        Some(clear),
        clear
    ));
    assert!(!clipboard_confirmation_is_submittable(
        true,
        Some(clear),
        clear
    ));
    assert!(!clipboard_confirmation_is_submittable(false, None, clear));
    assert!(!clipboard_confirmation_is_submittable(
        false,
        Some(ClipboardConfirmation::SetRetention(30)),
        ClipboardConfirmation::SetRetention(7),
    ));
}

#[gpui_kit::test]
fn clipboard_shelf_search_shortcut_selects_the_existing_query(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.surface_focus_handle.focus(window, cx);
        view.clipboard
            .test_input()
            .update(cx, |input, cx| input.set_value("history", window, cx));
    });
    dispatch_shortcut(cx, window, "cmd-f");
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
        assert_eq!(view.clipboard.test_input().read(cx).selected_range(), 0..7);
    });
}

#[gpui_kit::test]
fn typing_in_clipboard_search_closes_actions(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.clipboard.model.actions_open = true;
            view.clipboard.model.action_target = Some(1);
            view.clipboard.model.action_selected = 3;
            cx.notify();
        });
        window.render_frame(cx);
        window.click("clipboard-shelf-search", cx);
        window.input("history", cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        view.read_with(cx, |view, _| {
            assert!(!view.clipboard.model.actions_open);
            assert_eq!(view.clipboard.model.action_target, None);
            assert_eq!(view.clipboard.model.action_selected, 0);
            assert_eq!(view.clipboard.model.query, "history");
        });
    });
}

#[gpui_kit::test]
fn clipboard_actions_close_before_handling_command_shortcuts(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.surface_focus_handle.focus(window, cx);
        view.clipboard.model.actions_open = true;
        view.clipboard.model.action_target = Some(1);
    });
    dispatch_shortcut(cx, window, "cmd-k");
    update_view_in_window(cx, window, &view, |view, _, _window| {
        assert!(!view.clipboard.model.actions_open);

        view.clipboard.model.actions_open = true;
        view.clipboard.model.action_target = Some(1);
    });
    dispatch_shortcut(cx, window, "cmd-f");
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.actions_open);
        assert!(view
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
    });
}

#[gpui_kit::test]
fn clipboard_refresh_survives_a_stale_action_target(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
    });

    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.clipboard.model.actions_open = true;
        view.clipboard.model.action_target = Some(999);
        view.clipboard.model.action_selected =
            LauncherView::clipboard_refresh_action(Screen::ClipboardShelf);
        let generation = view.clipboard.model.query_generation;

        view.execute_clipboard_action(view.clipboard.model.action_selected, cx);

        assert_eq!(view.clipboard.model.query_generation, generation + 1);
        assert!(!view.clipboard.model.actions_open);
        assert_eq!(view.clipboard.model.action_target, None);
    });
}

#[gpui_kit::test]
fn held_return_copies_a_shelf_item_once(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt;

    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
    });

    update_window(cx, window, |window, cx| {
        view.update(cx, |view, _| {
            view.clipboard.model.status = Some(crate::host::ClipboardSnapshot {
                recording: false,
                recording_enabled: false,
                available: true,
                paused_until_ms: None,
                retention_days: 7,
                storage_usage: Some((1, 4)),
                notice: None,
                items: vec![crate::host::ClipboardItem {
                    id: 1,
                    summary: "fixture".into(),
                    kind: "text".into(),
                    copied_at_ms: 0,
                    byte_count: 4,
                }],
            });
            view.clipboard.model.browsing = true;
            view.clipboard.model.selected = 0;
        });
        let generation = view.read(cx).clipboard.model.operation_generation;

        window.key_down("enter", true, cx);
        assert_eq!(
            view.read(cx).clipboard.model.operation_generation,
            generation
        );

        window.key_down("enter", false, cx);
        assert_eq!(
            view.read(cx).clipboard.model.operation_generation,
            generation + 1
        );

        window.key_up("enter", cx);
        window.key_down("enter", true, cx);
        assert_eq!(
            view.read(cx).clipboard.model.operation_generation,
            generation + 1
        );
    });
}

#[gpui_kit::test]
fn held_command_k_does_not_toggle_shelf_actions_twice(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt;

    cx.update(gpui_kit::init);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
    });

    update_window(cx, window, |window, cx| {
        window.key_down(&primary_shortcut("k"), false, cx);
        assert!(view.read(cx).clipboard.model.actions_open);

        crate::platform::set_key_event_is_repeat_for_test(true);
        window.key_down(&primary_shortcut("k"), true, cx);
        crate::platform::set_key_event_is_repeat_for_test(false);
        assert!(view.read(cx).clipboard.model.actions_open);
    });
}

#[gpui_kit::test]
fn clipboard_confirmation_blocks_shortcuts_and_keeps_its_target(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::ClipboardShelf;
        view.clipboard.model.status = Some(crate::host::ClipboardSnapshot {
            recording: false,
            recording_enabled: false,
            available: true,
            paused_until_ms: None,
            retention_days: 7,
            storage_usage: Some((2, 2)),
            notice: None,
            items: (1..=2)
                .map(|id| crate::host::ClipboardItem {
                    id,
                    summary: id.to_string(),
                    kind: "text".into(),
                    copied_at_ms: 0,
                    byte_count: 1,
                })
                .collect(),
        });
        view.request_delete_clipboard_item(1, cx);
        view.handle_key(
            "down",
            KeyModifiers {
                command: true,
                modified: true,
                ..Default::default()
            },
            window,
            cx,
        );
        assert_eq!(view.clipboard.model.selected_item().unwrap().id, 1);
        view.clipboard.model.selected = 1; // A refreshed snapshot changes selection.
        view.confirm_clipboard_delete(cx);
        assert_eq!(view.clipboard.model.selected_item().unwrap().id, 1);
        view.clipboard
            .model
            .status
            .as_mut()
            .unwrap()
            .items
            .remove(0);
        view.clipboard.model.selected = 0;
        view.confirm_clipboard_delete(cx); // Missing target must not authorize item 2.
        assert_eq!(view.clipboard.model.operation_generation, 0);
        view.handle_key("escape", KeyModifiers::default(), window, cx);
        assert!(view.clipboard.model.delete_pending.is_none());
        view.clipboard.model.delete_pending = Some(1);
        view.screen = Screen::Launcher;
        view.root_navigation_open = true;
        view.handle_key("escape", KeyModifiers::default(), window, cx);
        assert!(!view.root_navigation_open);
        assert_eq!(view.clipboard.model.delete_pending, Some(1));
    });
}

#[gpui_kit::test]
fn clipboard_actions_panel_stays_inside_the_page(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let viewport = cx
        .update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::Clipboard;
                view.clipboard.model.status = Some(crate::host::ClipboardSnapshot {
                    recording: true,
                    recording_enabled: true,
                    available: true,
                    paused_until_ms: None,
                    retention_days: 7,
                    storage_usage: Some((1, 4)),
                    notice: None,
                    items: vec![crate::host::ClipboardItem {
                        id: 1,
                        summary: "fixture".into(),
                        kind: "text".into(),
                        copied_at_ms: 0,
                        byte_count: 4,
                    }],
                });
                view.clipboard.model.browsing = true;
                view.clipboard.model.actions_open = true;
                view.clipboard.model.action_target = Some(1);
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("clipboard-action-row-0").is_some());
            window.viewport_size()
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window, cx);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("clipboard-inspector-scroll").is_some());
        assert!(window.try_find("clipboard-search").is_some());
    });
    let panel = visual
        .debug_bounds("clipboard-actions")
        .expect("clipboard actions panel bounds");
    assert_eq!(panel.size.width, px(metrics::MENU_WIDTH));
    assert!(
        panel.left() >= px(0.) && panel.right() <= viewport.width,
        "panel={panel:?} viewport={viewport:?}"
    );
    assert!(
        panel.bottom() <= viewport.height,
        "panel={panel:?} viewport={viewport:?}"
    );
}

#[gpui_kit::test]
fn empty_clipboard_pages_expose_refresh_without_a_target(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::Clipboard;
        view.clipboard.model.status = None;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_window(cx, window);
    cx.run_until_parked();
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("clipboard-refresh").is_some());
        assert!(window.try_find("clipboard-page-actions").is_none());
    });
    update_view(cx, &view, |view, cx| {
        view.open_empty_clipboard_actions(cx);
        assert!(view.clipboard.model.actions_open);
        assert_eq!(view.clipboard.model.action_target, None);
        let refresh_idx = LauncherView::clipboard_refresh_action(Screen::Clipboard);
        let count = view.current_clipboard_actions().len();
        assert_eq!(view.clipboard.model.action_selected, refresh_idx);
        view.move_clipboard_action(-1, count, cx);
        assert_eq!(view.clipboard.model.action_selected, refresh_idx);
        view.move_clipboard_action(1, count, cx);
        assert_eq!(view.clipboard.model.action_selected, refresh_idx);
        view.execute_clipboard_action(refresh_idx, cx);
        assert!(!view.clipboard.model.actions_open);

        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.open_empty_clipboard_actions(cx);
        let shelf_refresh = LauncherView::clipboard_refresh_action(Screen::ClipboardShelf);
        let shelf_count = view.current_clipboard_actions().len();
        assert_eq!(view.clipboard.model.action_selected, shelf_refresh);
        view.move_clipboard_action(-1, shelf_count, cx);
        assert_eq!(view.clipboard.model.action_selected, shelf_refresh);
        view.move_clipboard_action(1, shelf_count, cx);
        assert_eq!(view.clipboard.model.action_selected, shelf_refresh);
        view.execute_clipboard_action(shelf_refresh, cx);
        assert!(!view.clipboard.model.actions_open);
        assert_eq!(view.clipboard.model.action_selected, 0);
    });
}

#[gpui_kit::test]
fn command_y_closes_a_clipboard_preview_and_command_l_restores_search(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt;

    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::Clipboard;
        view.clipboard
            .test_input()
            .update(cx, |input, cx| input.focus(window, cx));
        view.clipboard.model.status = Some(crate::host::ClipboardSnapshot {
            recording: false,
            recording_enabled: false,
            available: true,
            paused_until_ms: None,
            retention_days: 7,
            storage_usage: Some((1, 4)),
            notice: None,
            items: vec![crate::host::ClipboardItem {
                id: 1,
                summary: "fixture".into(),
                kind: "text".into(),
                copied_at_ms: 0,
                byte_count: 4,
            }],
        });
        view.clipboard.model.browsing = true;
        view.clipboard.model.selected = 0;
        view.preview.open = true;
    });
    update_window(cx, window, |window, cx| {
        window.key_down(&primary_shortcut("y"), false, cx);
    });
    cx.update(|cx| {
        assert!(!view.read(cx).preview.open);
        view.update(cx, |view, _| {
            view.screen = Screen::FileSearch;
            view.model.rows = vec![file_row("file-a", "a.txt")].into();
            view.model.selected = 0;
            view.file_search.browsing = true;
            view.preview.open = true;
        });
    });
    update_window(cx, window, |window, cx| {
        window.key_down(&primary_shortcut("l"), false, cx);
    });
    read_view(cx, &view, |view, _| {
        assert!(!view.preview.open);
        assert_eq!(view.screen, Screen::FileSearch);
    });
}

#[gpui_kit::test]
fn platform_escape_cancels_a_clipboard_confirmation_before_leaving_settings(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_settings(window, cx);
        view.settings_editor.model.selected = SettingsCategory::Clipboard;
        view.settings_editor.modal_return_focus =
            Some(view.settings_editor.controls().focus_handle.clone());
        view.clipboard.controls.confirmation = Some(ClipboardConfirmation::Clear);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);

    let handled = cx
        .update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.settings_editor
                    .controls()
                    .focus_handle
                    .focus(window, cx);
                view.handle_settings_escape_from_platform(window, cx)
            })
        })
        .unwrap();
    assert!(handled);
    cx.run_until_parked();
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.controls.confirmation.is_none());
        assert_eq!(view.screen, Screen::Settings);
        assert!(view
            .settings_editor
            .controls()
            .focus_handle
            .is_focused(window));
    });
}

#[gpui_kit::test]
fn shelf_header_uses_window_controls_and_back_only_for_actions(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::ClipboardShelf;
        view.kind = ViewKind::ClipboardShelf;
        view.clipboard.model.query = "fixture".to_owned();
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(360.), px(360.)));
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("shelf-escape").is_none());
        assert!(window.try_find("shelf-back-to-items").is_none());
        if crate::platform::WINDOW_CONTROLS
            == crate::platform::WindowControlsStyle::TrailingCaptionButtons
        {
            let minimize = window.find("product-window-minimize").bounds();
            let resize = window.find("product-window-resize").bounds();
            let close = window.find("product-window-close").bounds();
            assert!(minimize.right() <= resize.left());
            assert!(resize.right() <= close.left());
            assert!(close.left() > window.viewport_size().width / 2.0);
        } else {
            assert!(window.try_find("product-window-close").is_none());
            assert!(window.try_find("product-window-minimize").is_none());
            assert!(window.try_find("product-window-resize").is_none());
        }
    });
    let title = visual.update(|window, _| window.find("shelf-drag-region").bounds());
    assert!(title.top() >= px(metrics::TITLE_BAR_INSET));
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.focus_active_editor(window, cx));
        window.press("escape", cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::ClipboardShelf);
        assert!(view.clipboard.model.query.is_empty());
    });

    update_view(cx, &view, |view, cx| {
        view.clipboard.model.actions_open = true;
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("shelf-refresh").is_none());
        window.click("shelf-back-to-items", cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert!(!view.clipboard.model.actions_open);
        assert_eq!(view.screen, Screen::ClipboardShelf);
    });

    update_view(cx, &view, |view, cx| {
        view.clipboard.model.delete_pending = Some(42);
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("shelf-delete-dialog").is_some());
        window.press("escape", cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert!(view.clipboard.model.delete_pending.is_none());
        assert_eq!(view.screen, Screen::ClipboardShelf);
    });
}

#[gpui_kit::test]
fn clipboard_settings_expose_real_choices_and_confirm_destructive_changes(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::Settings;
        view.settings_editor.model.selected = SettingsCategory::Clipboard;
        view.clipboard.model.status = Some(crate::host::ClipboardSnapshot {
            recording: true,
            recording_enabled: true,
            available: true,
            paused_until_ms: None,
            retention_days: 30,
            storage_usage: Some((0, 0)),
            notice: None,
            items: Vec::new(),
        });
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        window.click("clipboard-retention", cx);
    });
    cx.run_until_parked();
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("clipboard-retention-90").is_some());
        window.click("clipboard-retention-1", cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            view.read(cx).clipboard.controls.confirmation,
            Some(ClipboardConfirmation::SetRetention(1))
        );
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("clipboard-confirm-prompt").is_some());
        window.click("clipboard-confirm-cancel", cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert!(view.clipboard.controls.confirmation.is_none());
        assert!(!view.clipboard.model.loading);
    });

    render_and_update(cx, window, |window, cx| {
        window.click("clipboard-pause", cx);
    });
    cx.run_until_parked();
    render_and_update(cx, window, |window, cx| {
        for id in [
            "clipboard-resume",
            "clipboard-pause-5",
            "clipboard-pause-15",
            "clipboard-pause-60",
        ] {
            assert!(window.try_find(id).is_some(), "missing pause choice {id}");
        }
        window.click("clipboard-resume", cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert!(view.clipboard.controls.confirmation.is_none());
    });
}

#[gpui_kit::test]
fn v3_k07_clipboard_typed_actions_link_filter_and_json_handoff(cx: &mut TestAppContext) {
    let text_item = crate::host::ClipboardItem {
        id: 11,
        summary: r#"{"recent":["JSON 工作台"]}"#.into(),
        kind: "text".into(),
        copied_at_ms: 0,
        byte_count: 28,
    };
    let image_item = crate::host::ClipboardItem {
        id: 12,
        summary: "photo.png".into(),
        kind: "image".into(),
        copied_at_ms: 0,
        byte_count: 1024,
    };
    let link_item = crate::host::ClipboardItem {
        id: 13,
        summary: "https://example.org".into(),
        kind: "link".into(),
        copied_at_ms: 0,
        byte_count: 19,
    };

    assert!(crate::launcher::view::clipboard::clipboard_actions_for(
        Screen::Clipboard,
        Some(&text_item),
        true
    )
    .contains(&crate::launcher::view::clipboard::ClipboardActionKind::OpenInJsonWorkspace));
    assert!(!crate::launcher::view::clipboard::clipboard_actions_for(
        Screen::Clipboard,
        Some(&image_item),
        true
    )
    .contains(&crate::launcher::view::clipboard::ClipboardActionKind::OpenInJsonWorkspace));
    assert!(ClipboardKindFilter::Link.matches(&link_item.kind));
    assert!(!ClipboardKindFilter::Text.matches(&link_item.kind));

    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _window| {
        view.screen = Screen::Clipboard;
        view.clipboard.model.apply(crate::host::ClipboardSnapshot {
            recording: true,
            recording_enabled: true,
            available: true,
            paused_until_ms: None,
            retention_days: 7,
            storage_usage: Some((3, 1071)),
            notice: None,
            items: vec![text_item.clone(), image_item.clone(), link_item.clone()],
        });
        view.clipboard.model.browsing = true;
        view.clipboard.model.selected = 0;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(916.), px(272.5)));
        assert!(window.try_find("clipboard-footer").is_none());
        assert!(window.try_find("clipboard-open-json-11").is_some());
        assert!(window.try_find("clipboard-actions-11").is_some());

        view.update(cx, |view, cx| {
            view.clipboard.model.selected = 1;
            cx.notify();
        });
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("clipboard-open-json-11").is_none());
        assert!(window.try_find("clipboard-open-json-12").is_none());
        assert!(window.try_find("clipboard-actions-12").is_some());

        view.update(cx, |view, cx| {
            view.clipboard.model.selected = 2;
            cx.notify();
        });
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("clipboard-open-json-13").is_none());
        assert!(window.try_find("clipboard-actions-13").is_some());
        assert!(crate::launcher::view::clipboard::clipboard_actions_for(
            Screen::Clipboard,
            Some(&link_item),
            true
        )
        .contains(&crate::launcher::view::clipboard::ClipboardActionKind::OpenInJsonWorkspace));

        // Switching to PluginWorkspace with tool_return_origin = Clipboard restores origin query, filter, and selection on Esc.
        view.update(cx, |view, cx| {
            view.clipboard.model.query = "https".into();
            view.clipboard
                .model
                .set_kind_filter(ClipboardKindFilter::Text);
            view.clipboard.model.browsing = true;
            view.clipboard.model.selected = 0;
            view.tool_return_origin =
                Some(crate::launcher::view::clipboard::WorkspaceReturnOrigin {
                    screen: Screen::Clipboard,
                    query: "https".into(),
                    kind_filter: ClipboardKindFilter::Text,
                    item_id: Some(11),
                    browsing: true,
                    scroll_offset_y: 0.0,
                });
            view.screen = Screen::PluginWorkspace;
            cx.notify();
        });
        window.press("escape", cx);
        let restored = view.read(cx);
        assert_eq!(restored.screen, Screen::Clipboard);
        assert_eq!(restored.clipboard.model.query, "https");
        assert_eq!(
            restored.clipboard.model.kind_filter,
            ClipboardKindFilter::Text
        );
        assert_eq!(restored.clipboard.model.selected_id(), Some(11));
    });
}

#[gpui_kit::test]
fn v3_clipboard_10_11_12_link_l10n_origin_return_and_pending_workspace_cleanup(
    cx: &mut TestAppContext,
) {
    assert_eq!(components::clipboard_kind_label(Locale::En, "link"), "Link");
    assert_eq!(components::clipboard_kind_label(Locale::Zh, "link"), "链接");
    assert_eq!(components::clipboard_kind_icon("link"), IconName::Link);

    // Real open_clipboard_item_in_json_workspace flow must preserve return origin across open_screen(PluginWorkspace)
    // and dispose un-adopted workspace invocations on stale/cancelled/closed replies.
    let directory = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                directory.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    let session_id = live.enter_runtime_for_test(|| live.reserve_activation().unwrap());
    let json_text = r#"{"ok":true}"#;
    let payload = anywhere_platform::clipboard::ClipboardPayload::text(json_text);
    // Open shelf and clipboard view to verify real origin return & stale disposal.
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _window| {
        view.live = Some(live.clone());
        view.live_state.session_id = Some(session_id);
        view.presence.presented = true;
        view.screen = Screen::Clipboard;
        view.clipboard.model.apply(crate::host::ClipboardSnapshot {
            recording: true,
            recording_enabled: true,
            available: true,
            paused_until_ms: None,
            retention_days: 7,
            storage_usage: Some((1, json_text.len() as u32)),
            notice: None,
            items: vec![crate::host::ClipboardItem {
                id: 77,
                summary: json_text.into(),
                kind: "text".into(),
                copied_at_ms: 0,
                byte_count: json_text.len(),
            }],
        });
        view.clipboard
            .model
            .set_kind_filter(ClipboardKindFilter::Text);
        view.clipboard.model.browsing = true;
        view.clipboard.model.selected = 0;
        let _ = payload;
        cx.notify();
    });
    // Opening from ClipboardShelf and pressing Esc must return to ClipboardShelf (not Launcher / not closing window).
    let shelf_live = live.clone();
    let (shelf_window, shelf_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::clipboard_shelf(window, cx, shelf_live, Locale::En))
    });
    update_view_in_window(cx, shelf_window, &shelf_view, |view, cx, window| {
        view.live_state.session_id = Some(session_id);
        view.presence.presented = true;
        view.clipboard.model.apply(crate::host::ClipboardSnapshot {
            recording: true,
            recording_enabled: true,
            available: true,
            paused_until_ms: None,
            retention_days: 7,
            storage_usage: Some((1, json_text.len() as u32)),
            notice: None,
            items: vec![crate::host::ClipboardItem {
                id: 88,
                summary: json_text.into(),
                kind: "text".into(),
                copied_at_ms: 0,
                byte_count: json_text.len(),
            }],
        });
        view.clipboard.model.browsing = true;
        view.clipboard.model.selected = 0;
        view.open_clipboard_item_in_json_workspace(88, cx);
        let _ = window;
    });
    // Wait for async reply; also test returning from PluginWorkspace on Shelf restores ClipboardShelf cleanly.
    cx.run_until_parked();
    update_view_in_window(cx, shelf_window, &shelf_view, |view, cx, window| {
        view.open_screen(Screen::PluginWorkspace, window, cx);
        view.tool_return_origin = Some(crate::launcher::view::clipboard::WorkspaceReturnOrigin {
            screen: Screen::ClipboardShelf,
            query: String::new(),
            kind_filter: ClipboardKindFilter::All,
            item_id: Some(88),
            browsing: true,
            scroll_offset_y: 0.0,
        });
    });
    update_window(cx, shelf_window, |window, cx| {
        window.press("escape", cx);
    });
    read_view(cx, &shelf_view, |view, _| {
        assert_eq!(view.screen, Screen::ClipboardShelf);
        assert_eq!(view.clipboard.model.selected_id(), Some(88));
    });

    // Missing item fallback: returning when item 999 was deleted clamps safely without panic.
    update_view_in_window(cx, shelf_window, &shelf_view, |view, cx, window| {
        view.open_screen(Screen::PluginWorkspace, window, cx);
        view.tool_return_origin = Some(crate::launcher::view::clipboard::WorkspaceReturnOrigin {
            screen: Screen::ClipboardShelf,
            query: String::new(),
            kind_filter: ClipboardKindFilter::All,
            item_id: Some(999),
            browsing: true,
            scroll_offset_y: 0.0,
        });
    });
    update_window(cx, shelf_window, |window, cx| {
        window.press("escape", cx);
    });
    read_view(cx, &shelf_view, |view, _| {
        assert_eq!(view.screen, Screen::ClipboardShelf);
        assert!(!view.clipboard.model.browsing);
        assert_eq!(view.clipboard.model.selected, 0);
    });

    let inv_stale = "inv-stale-dispose";
    // Directly invoke stale action destination reply via poll_action_result channel:
    update_view_in_window(cx, window, &view, |view, cx, _| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        view.poll_action_result(rx, cx);
        view.live_state.generation = view.live_state.generation.wrapping_add(1);
        let _ = tx.send(Ok(anywhere_protocol::ActionResult {
            session_id,
            revision: 1,
            status: anywhere_protocol::ActionStatus::Succeeded,
            error: None,
            warning: None,
            output_text: None,
            view: Some(anywhere_protocol::HostView::NativeTool {
                id: "plugin.workspace".into(),
                input: inv_stale.into(),
            }),
            close_window: false,
            execution_session_id: None,
        }));
    });
    cx.run_until_parked();
    assert!(
        live.launcher_diagnostics()
            .disposed_plugin_workspaces
            .iter()
            .any(|id| id == inv_stale),
        "stale PluginWorkspace destination reply must be disposed in Core"
    );
}

#[gpui_kit::test]
fn clipboard_menu_tracks_first_and_last_rows_without_covering_inspector(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::Clipboard;
        view.clipboard
            .model
            .apply(clipboard_snapshot(&[1, 2, 3, 4, 5]));
        view.clipboard.model.browsing = true;
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(916.), px(393.)));
    for (id, row_id) in [(1, "clipboard-item-1"), (5, "clipboard-item-5")] {
        update_view(cx, &view, |view, cx| {
            view.open_clipboard_actions(id, cx);
        });
        render_and_update(cx, window, |window, _| {
            let row = window.find(row_id).bounds();
            let menu = window.find("clipboard-actions").bounds();
            assert!(menu.right() <= row.right());
            assert!(menu.top() >= px(0.) && menu.bottom() <= window.viewport_size().height);
            if id == 1 {
                assert!(menu.top() >= row.bottom());
            } else {
                assert!(menu.bottom() <= row.top());
            }
        });
        update_view(cx, &view, |view, cx| view.close_clipboard_actions(cx));
    }
}

fn prepare_clipboard_text_preview(view: &mut LauncherView, summary: &str, text: &str) {
    view.set_presented_for_test(true);
    let mut snapshot = clipboard_snapshot(&[1]);
    snapshot.items[0].summary = summary.to_owned();
    snapshot.items[0].byte_count = text.len();
    view.screen = Screen::Clipboard;
    view.clipboard.model.apply(snapshot);
    view.clipboard.model.browsing = true;
    view.clipboard.model.loading = true;
    let mut inspector = crate::launcher::view::state::ClipboardInspector {
        thumbnail: None,
        loading: false,
        item_id: 1,
        revision: (0, 0, 0),
        text: None,
        pages: Vec::new(),
        selected_page: 0,
    };
    inspector.set_text(Some(text.to_owned()));
    view.clipboard.controls.inspector = Some(inspector);
}

#[gpui_kit::test]
fn pure_color_clipboard_preview_omits_duplicate_text_and_expands_swatch(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        prepare_clipboard_text_preview(view, "#3B82F6", "#3B82F6");
        cx.notify();
    });
    for (viewport, narrow) in [
        (gpui_kit::size(px(916.), px(560.)), false),
        (gpui_kit::size(px(360.), px(480.)), true),
    ] {
        update_view(cx, &view, |view, cx| {
            view.clipboard.controls.detail_overlay_open = narrow;
            cx.notify();
        });
        sync_test_viewport(cx, window, viewport);
        render_and_update(cx, window, |window, _| {
            assert!(window.try_find("clipboard-inspector-scroll").is_none());
            assert!(window.try_find("clipboard-copy-color-0").is_some());
            assert!(window.try_find("clipboard-copy-color-1").is_some());
            assert!(window.try_find("clipboard-inspector-metadata").is_some());
            let swatch = window.find("clipboard-color-swatch").bounds();
            let section = window.find("clipboard-color-section").bounds();
            assert!(
                swatch.size.height > px(metrics::ROW_HEIGHT_COMFORTABLE),
                "color swatch should fill the space left by the omitted text preview: swatch={swatch:?} section={section:?}"
            );
        });
    }
}

#[gpui_kit::test]
fn color_clipboard_preview_keeps_text_for_changed_body_or_additional_pages(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        prepare_clipboard_text_preview(view, "#3B82F6", "#3B82F6\nkeep this note");
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(916.), px(560.)));
    render_and_update(cx, window, |window, _| {
        assert!(window.try_find("clipboard-inspector-scroll").is_some());
        assert_eq!(
            window.find("clipboard-color-swatch").bounds().size.height,
            px(metrics::ROW_HEIGHT_COMFORTABLE)
        );
        assert!(window.try_find("clipboard-copy-color-0").is_some());
        assert!(window.try_find("clipboard-copy-color-1").is_some());
    });

    update_view(cx, &view, |view, cx| {
        let inspector = view.clipboard.controls.inspector.as_mut().unwrap();
        inspector.set_text(Some("#3B82F6".to_owned()));
        inspector.pages.push(7..7);
        cx.notify();
    });
    render_and_update(cx, window, |window, _| {
        assert!(window.try_find("clipboard-inspector-scroll").is_some());
        assert!(window.try_find("clipboard-inspector-page-0").is_some());
        assert!(window.try_find("clipboard-inspector-page-1").is_some());
        assert_eq!(
            window.find("clipboard-color-swatch").bounds().size.height,
            px(metrics::ROW_HEIGHT_COMFORTABLE)
        );
    });
}
