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
    cx.update(|cx| {
        view.update(cx, |view, _| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.live = Some(Arc::new(live));
            view.clipboard.model.apply(clipboard_snapshot(&[7, 42]));
            assert!(view.select_clipboard_item(42));
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(360.), px(360.)));
    cx.update_window(window, |_, window, cx| {
        let button = window.find("shelf-copy-42").bounds();
        assert!(button.left() >= window.find("shelf-more-42").bounds().right());
        assert!(button.right() <= window.viewport_size().width);
        assert!(window.try_find("shelf-copy-7").is_none());
        let previous = view.read(cx).clipboard.model.operation_generation;
        window.click("shelf-copy-42", cx);
        assert_eq!(
            view.read(cx).clipboard.model.operation_generation,
            previous + 1
        );
        assert_eq!(view.read(cx).clipboard.model.selected_id(), Some(42));
    })
    .unwrap();
}

#[gpui_kit::test]
fn shelf_command_arrows_reveal_the_selected_row(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, _| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.clipboard
                .model
                .apply(clipboard_snapshot(&(1..=30).collect::<Vec<_>>()));
            view.clipboard.model.browsing = true;
            view.clipboard.model.copied_item = Some(1);
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(480.), px(520.)));
    let command = KeyModifiers {
        command: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        modified: true,
        ..Default::default()
    };
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| view.handle_key("down", command, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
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
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let view = view.read(cx);
        assert_eq!(view.clipboard.model.selected_id(), Some(1));
        assert_eq!(
            ScrollHandles::base(&view.clipboard.controls.shelf_scroll)
                .offset()
                .y,
            px(0.)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn selecting_a_clipboard_row_restores_search_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        window.blur(cx);
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.clipboard.model.apply(clipboard_snapshot(&[17]));
            view.select_clipboard_row(Screen::ClipboardShelf, 0, 17, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        assert!(view
            .read(cx)
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
    })
    .unwrap();
}

#[gpui_kit::test]
fn pointer_actions_keep_the_rendered_clipboard_item_identity(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for screen in [Screen::Clipboard, Screen::ClipboardShelf] {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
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
        })
        .unwrap();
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
        cx.update_window(window, |_, window, cx| {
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
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn paging_clipboard_history_keeps_selection_within_the_active_filter(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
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
    })
    .unwrap();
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
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.surface_focus_handle.focus(window, cx);
            view.clipboard
                .test_input()
                .update(cx, |input, cx| input.set_value("history", window, cx));
        });
    })
    .unwrap();
    dispatch_shortcut(cx, window, "cmd-f");
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(view
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
        assert_eq!(view.clipboard.test_input().read(cx).selected_range(), 0..7);
    })
    .unwrap();
}

#[gpui_kit::test]
fn typing_in_clipboard_search_closes_actions(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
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
    })
    .unwrap();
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
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.surface_focus_handle.focus(window, cx);
            view.clipboard.model.actions_open = true;
            view.clipboard.model.action_target = Some(1);
        });
    })
    .unwrap();
    dispatch_shortcut(cx, window, "cmd-k");
    cx.update_window(window, |_, _window, cx| {
        view.update(cx, |view, _| {
            assert!(!view.clipboard.model.actions_open);

            view.clipboard.model.actions_open = true;
            view.clipboard.model.action_target = Some(1);
        });
    })
    .unwrap();
    dispatch_shortcut(cx, window, "cmd-f");
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.actions_open);
        assert!(view
            .clipboard
            .test_input()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
    })
    .unwrap();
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
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
                },
            )
        })
        .unwrap();

    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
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
    })
    .unwrap();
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
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
                },
            )
        })
        .unwrap();

    cx.update_window(window, |_, window, cx| {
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
    })
    .unwrap();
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
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
                },
            )
        })
        .unwrap();

    cx.update_window(window, |_, window, cx| {
        window.key_down(&primary_shortcut("k"), false, cx);
        assert!(view.read(cx).clipboard.model.actions_open);

        crate::platform::set_key_event_is_repeat_for_test(true);
        window.key_down(&primary_shortcut("k"), true, cx);
        crate::platform::set_key_event_is_repeat_for_test(false);
        assert!(view.read(cx).clipboard.model.actions_open);
    })
    .unwrap();
}

#[gpui_kit::test]
fn clipboard_confirmation_blocks_shortcuts_and_keeps_its_target(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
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
    })
    .unwrap();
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
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("clipboard-inspector-scroll").is_some());
        assert!(window.try_find("clipboard-search").is_some());
    })
    .unwrap();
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
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.status = None;
            cx.notify();
        });
    });
    sync_test_viewport_to_desired(cx, window, &view);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("clipboard-refresh").is_some());
        assert!(window.try_find("clipboard-page-actions").is_none());
    })
    .unwrap();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.open_empty_clipboard_actions(cx);
            assert!(view.clipboard.model.actions_open);
            assert_eq!(view.clipboard.model.action_target, None);
            assert_eq!(view.clipboard.model.action_selected, 3);
            view.move_clipboard_action(-1, 4, cx);
            assert_eq!(view.clipboard.model.action_selected, 3);
            view.move_clipboard_action(1, 4, cx);
            assert_eq!(view.clipboard.model.action_selected, 3);
            view.execute_clipboard_action(3, cx);
            assert!(!view.clipboard.model.actions_open);

            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.open_empty_clipboard_actions(cx);
            assert_eq!(view.clipboard.model.action_selected, 4);
            view.move_clipboard_action(-1, 5, cx);
            assert_eq!(view.clipboard.model.action_selected, 4);
            view.move_clipboard_action(1, 5, cx);
            assert_eq!(view.clipboard.model.action_selected, 4);
            view.execute_clipboard_action(4, cx);
            assert!(!view.clipboard.model.actions_open);
            assert_eq!(view.clipboard.model.action_selected, 0);
        });
    });
}

#[gpui_kit::test]
fn command_y_closes_a_clipboard_preview_and_command_l_restores_search(cx: &mut TestAppContext) {
    use gpui_kit::test::TestEventExt;

    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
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
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.key_down(&primary_shortcut("y"), false, cx);
    })
    .unwrap();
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
    cx.update_window(window, |_, window, cx| {
        window.key_down(&primary_shortcut("l"), false, cx);
    })
    .unwrap();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.preview.open);
        assert_eq!(view.screen, Screen::FileSearch);
    });
}

#[gpui_kit::test]
fn platform_escape_cancels_a_clipboard_confirmation_before_leaving_settings(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Settings;
            view.settings_editor.model.selected = SettingsCategory::Clipboard;
            view.settings_editor.modal_return_focus =
                Some(view.settings_editor.controls().focus_handle.clone());
            view.clipboard.controls.confirmation = Some(ClipboardConfirmation::Clear);
            cx.notify();
        });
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
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.controls.confirmation.is_none());
        assert_eq!(view.screen, Screen::Settings);
        assert!(view
            .settings_editor
            .controls()
            .focus_handle
            .is_focused(window));
    })
    .unwrap();
}

#[gpui_kit::test]
fn shelf_header_uses_window_controls_and_back_only_for_actions(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.kind = ViewKind::ClipboardShelf;
            view.clipboard.model.query = "fixture".to_owned();
            cx.notify();
        });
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
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.screen, Screen::ClipboardShelf);
        assert!(view.clipboard.model.query.is_empty());
    });

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.clipboard.model.actions_open = true;
            cx.notify();
        });
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("shelf-refresh").is_none());
        window.click("shelf-back-to-items", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.actions_open);
        assert_eq!(view.screen, Screen::ClipboardShelf);
    });

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.clipboard.model.delete_pending = Some(42);
            cx.notify();
        });
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("shelf-delete-dialog").is_some());
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.delete_pending.is_none());
        assert_eq!(view.screen, Screen::ClipboardShelf);
    });
}

#[gpui_kit::test]
fn clipboard_settings_expose_real_choices_and_confirm_destructive_changes(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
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
    });
    sync_test_viewport_to_desired(cx, window, &view);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("clipboard-retention", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("clipboard-retention-90").is_some());
        window.click("clipboard-retention-1", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            view.read(cx).clipboard.controls.confirmation,
            Some(ClipboardConfirmation::SetRetention(1))
        );
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("clipboard-confirm-prompt").is_some());
        window.click("clipboard-confirm-cancel", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.clipboard.controls.confirmation.is_none());
        assert!(!view.clipboard.model.loading);
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("clipboard-pause", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "clipboard-resume",
            "clipboard-pause-5",
            "clipboard-pause-15",
            "clipboard-pause-60",
        ] {
            assert!(window.try_find(id).is_some(), "missing pause choice {id}");
        }
        window.click("clipboard-resume", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.clipboard.controls.confirmation.is_none());
    });
}
