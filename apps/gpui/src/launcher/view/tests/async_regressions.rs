use super::*;

fn clipboard_snapshot(ids: &[i64]) -> crate::host::ClipboardSnapshot {
    crate::host::ClipboardSnapshot {
        recording: false,
        recording_enabled: false,
        available: true,
        paused_until_ms: None,
        retention_days: 30,
        storage_usage: Some((ids.len() as u32, 0)),
        notice: None,
        items: ids
            .iter()
            .map(|id| crate::host::ClipboardItem {
                id: *id,
                summary: format!("entry {id}"),
                kind: "text".to_owned(),
                copied_at_ms: 0,
                byte_count: 1,
            })
            .collect(),
    }
}

#[gpui_kit::test]
fn initial_clipboard_reads_cannot_replace_a_newer_search(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for screen in [Screen::Clipboard, Screen::ClipboardShelf] {
        let (initial_sender, initial_receiver) = tokio::sync::oneshot::channel();
        let (search_sender, search_receiver) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = screen;
                view.clipboard.model.query.clear();
                let before = view.clipboard.model.query_generation;
                view.begin_clipboard_read(initial_receiver, cx);
                assert_eq!(view.clipboard.model.query_generation, before + 1);
                assert!(view.clipboard.model.loading);

                view.clipboard.model.query = "needle".to_owned();
                view.begin_clipboard_read(search_receiver, cx);
                assert_eq!(view.clipboard.model.query_generation, before + 2);
            });
        });
        search_sender.send(Ok(clipboard_snapshot(&[2]))).unwrap();
        cx.run_until_parked();
        initial_sender.send(Ok(clipboard_snapshot(&[1]))).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert_eq!(view.clipboard.model.query, "needle");
            assert_eq!(view.clipboard.model.items()[0].id, 2);
            assert!(!view.clipboard.model.loading);
        });
    }
}

#[gpui_kit::test]
fn clipboard_results_cannot_change_a_page_after_leaving_or_hiding(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for hide in [false, true] {
        let (query_sender, query_receiver) = tokio::sync::oneshot::channel();
        let (operation_sender, operation_receiver) = tokio::sync::oneshot::channel();
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::Clipboard;
                view.clipboard.model.query_generation = 1;
                view.clipboard.model.operation_generation = 1;
                view.poll_clipboard_search(query_receiver, 1, cx);
                view.poll_clipboard_operation(
                    operation_receiver,
                    1,
                    None,
                    false,
                    ClipboardOperationFailure::Copy,
                    cx,
                );
                if hide {
                    view.prepare_hide(cx);
                } else {
                    view.go_back(window, cx);
                }
                view.notice = Some("current page".to_owned());
            });
        })
        .unwrap();
        query_sender
            .send(Err("late search failure".to_owned()))
            .unwrap();
        operation_sender
            .send(Err("late copy failure".to_owned()))
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(view.read(cx).notice.as_deref(), Some("current page"));
        });
    }
}

#[gpui_kit::test]
fn preview_responses_are_rejected_after_close_selection_revision_or_page_changes(
    cx: &mut TestAppContext,
) {
    let (_window, view) = open_view(cx);
    for change in 0..6 {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let mut _newer_sender = None;
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::FileSearch;
                view.model.rows = vec![file_row("a", "a.txt"), file_row("b", "b.txt")].into();
                view.model.selected = 0;
                view.model.revision = 1;
                view.file_search.browsing = true;
                view.poll_preview(receiver, cx);
                match change {
                    0 => {
                        view.close_preview(cx);
                    }
                    1 => view.model.selected = 1,
                    2 => view.model.revision = 2,
                    3 => view.screen = Screen::Settings,
                    4 => view.live_state.generation += 1,
                    _ => {
                        // A newer preview request supersedes one for the same file.
                        let (sender, receiver) = tokio::sync::oneshot::channel();
                        _newer_sender = Some(sender);
                        view.poll_preview(receiver, cx);
                    }
                }
                view.notice = Some("current state".to_owned());
            });
        });
        let event = if change % 2 == 0 {
            Ok(crate::host::PreviewFile {
                id: "stale resource".to_owned(),
                paths: Vec::new(),
                title: "old preview".to_owned(),
            })
        } else {
            Err("old preview failure".to_owned())
        };
        sender.send(event).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert_eq!(view.notice.as_deref(), Some("current state"));
            assert!(!view.preview.open);
            assert!(!view.preview.busy);
        });
    }
}

#[gpui_kit::test]
fn native_preview_close_revokes_an_in_flight_update(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.apply(clipboard_snapshot(&[1]));
            view.clipboard.model.browsing = true;
            view.preview.open = true;
            view.preview.generation = 42;
            view.poll_preview(receiver, cx);
            view.apply_preview_poll(
                42,
                &PreviewPoll::Closed {
                    resource_id: "old panel".to_owned(),
                    application_active: true,
                },
                None,
                Some("old panel".to_owned()),
                cx,
            );
            view.notice = Some("panel closed".to_owned());
        });
    });
    sender
        .send(Ok(crate::host::PreviewFile {
            id: "late update".to_owned(),
            paths: Vec::new(),
            title: "late update".to_owned(),
        }))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.notice.as_deref(), Some("panel closed"));
        assert!(!view.preview.open);
        assert!(view.preview.host.is_none());
    });
}

#[gpui_kit::test]
fn closing_a_prepared_preview_cancels_the_queued_native_show(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.apply(clipboard_snapshot(&[1]));
            view.clipboard.model.browsing = true;
            let request = PreviewRequest {
                generation: view.preview.request_generation,
                session_generation: view.live_state.generation,
                screen: view.screen,
                target: PreviewTarget::Clipboard(1),
            };
            view.show_preview(
                crate::host::PreviewFile {
                    id: "prepared preview".to_owned(),
                    paths: Vec::new(),
                    title: "prepared preview".to_owned(),
                },
                request,
                cx,
            );
            view.close_preview(cx);
            view.notice = Some("closed before native show".to_owned());
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.notice.as_deref(), Some("closed before native show"));
        assert!(!view.preview.open);
        assert!(!view.preview.busy);
        assert!(view.preview.host.is_none());
    });
}

#[gpui_kit::test]
fn clipboard_preview_requests_follow_the_selected_item(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.clipboard.model.apply(clipboard_snapshot(&[1, 2]));
            view.clipboard.model.browsing = true;
            view.clipboard.model.selected = 0;
            view.poll_preview(receiver, cx);
            view.select_clipboard(1, cx);
            view.notice = Some("selected item 2".to_owned());
        });
    });
    sender
        .send(Err("preview of item 1 failed".to_owned()))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(view.read(cx).notice.as_deref(), Some("selected item 2"));
    });
}

#[gpui_kit::test]
fn a_failed_preview_update_keeps_the_current_panel_monitor_valid(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.apply(clipboard_snapshot(&[1]));
            view.clipboard.model.browsing = true;
            view.preview.open = true;
            view.preview.generation = 42;
            view.poll_preview(receiver, cx);
        });
    });
    sender
        .send(Err("current preview failure".to_owned()))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.notice.as_deref(), Some("current preview failure"));
        assert!(view.preview.open);
        assert_eq!(view.preview.generation, 42);
    });
}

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
fn disconnected_application_history_requests_finish_loading(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for search in [false, true] {
        let (session_sender, session_receiver) = tokio::sync::oneshot::channel();
        let (search_sender, search_receiver) = tokio::sync::oneshot::channel();
        drop(session_sender);
        drop(search_sender);
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::ApplicationHistory;
                view.app_history.model.loading = true;
                view.app_history.model.session_generation = 1;
                view.app_history.model.query_generation = 1;
                view.app_history.model.selected_source = Some("code".to_owned());
                view.app_history.model.query.clear();
                if search {
                    view.poll_app_history_search(
                        search_receiver,
                        1,
                        "code".to_owned(),
                        String::new(),
                        cx,
                    );
                } else {
                    view.poll_app_history_session(session_receiver, 1, cx);
                }
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert!(!view.app_history.model.loading);
            assert_eq!(view.notice_kind, components::NoticeKind::Error);
            assert_eq!(
                view.notice.as_deref(),
                Some(l10n::app_history_operation_failed(Locale::En).as_str())
            );
        });
    }
}

#[gpui_kit::test]
fn stale_clipboard_operations_preserve_the_newer_loading_state(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for event in [Ok(clipboard_snapshot(&[99])), Err("old failure".to_owned())] {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::ClipboardShelf;
                view.clipboard.model.operation_generation = 1;
                view.poll_clipboard_operation(
                    receiver,
                    1,
                    None,
                    false,
                    ClipboardOperationFailure::Delete,
                    cx,
                );
                // A second operation starts before the first one finishes.
                view.clipboard.model.operation_generation = 2;
                view.clipboard.model.loading = true;
                view.notice = Some("new operation".to_owned());
            });
        });
        sender.send(event).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert!(view.clipboard.model.loading);
            assert_eq!(view.notice.as_deref(), Some("new operation"));
        });
    }
}

#[gpui_kit::test]
fn application_history_without_sources_finishes_loading(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ApplicationHistory;
            view.app_history.model.begin_open();
            view.app_history.model.session_generation = 1;
            view.poll_app_history_session(receiver, 1, cx);
        });
    });
    sender.send(Ok((42, Vec::new()))).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.app_history.model.loading);
        assert_eq!(
            view.app_history.model.notice,
            Some(anywhere_core::features::application_history::model::Notice::Unconfigured)
        );
    });
}

#[gpui_kit::test]
fn application_history_fallback_actions_toggle_closed(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ApplicationHistory;
            view.toggle_fallback_app_history_actions(cx);
            assert!(view.app_history.model.fallback_actions_open);
            view.toggle_fallback_app_history_actions(cx);
            assert!(!view.app_history.model.fallback_actions_open);
        });
    });
}

#[gpui_kit::test]
fn clipboard_command_cannot_replace_new_query_results(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (operation_tx, operation_rx) = tokio::sync::oneshot::channel();
    let (query_tx, query_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.clipboard.model.operation_generation = 1;
            view.poll_clipboard_operation(
                operation_rx,
                1,
                None,
                false,
                ClipboardOperationFailure::Delete,
                cx,
            );
            view.clipboard.model.query_generation += 1;
            view.clipboard.model.query = "current".to_owned();
            view.poll_clipboard_search(query_rx, view.clipboard.model.query_generation, cx);
        });
    });
    query_tx.send(Ok(clipboard_snapshot(&[2]))).unwrap();
    cx.run_until_parked();
    operation_tx.send(Ok(clipboard_snapshot(&[1]))).unwrap();
    cx.run_until_parked();

    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.clipboard.model.items()[0].id, 2);
        assert_eq!(view.clipboard.model.query, "current");
    });
}

#[gpui_kit::test]
fn a_read_started_before_clipboard_delete_cannot_resurrect_the_row(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (operation_tx, operation_rx) = tokio::sync::oneshot::channel();
    let (query_tx, query_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.query_generation = 1;
            view.clipboard.model.operation_generation = 1;
            view.poll_clipboard_search(query_rx, 1, cx);
            view.poll_clipboard_operation(
                operation_rx,
                1,
                None,
                false,
                ClipboardOperationFailure::Delete,
                cx,
            );
        });
    });
    operation_tx.send(Ok(clipboard_snapshot(&[]))).unwrap();
    cx.run_until_parked();
    query_tx.send(Ok(clipboard_snapshot(&[1]))).unwrap();
    cx.run_until_parked();

    cx.update(|cx| assert!(view.read(cx).clipboard.model.items().is_empty()));
}

#[gpui_kit::test]
fn file_page_and_follow_share_cursor_without_reverting_selection(cx: &mut TestAppContext) {
    fn state(seq: u32, count: usize) -> Arc<anywhere_protocol::LauncherState> {
        Arc::new(anywhere_protocol::LauncherState {
            session_id: 1,
            revision: 2,
            snapshot_seq: seq,
            input: "report".to_owned(),
            file_search: Some(Box::new(anywhere_protocol::FileSearchProgress {
                next_cursor: Some("next".into()),
                ..Default::default()
            })),
            candidates: Arc::new(
                (0..count)
                    .map(|i| {
                        serde_json::from_value(serde_json::json!({
                            "id": format!("file-{i}"),
                            "kind": "file",
                            "title": format!("report-{i}.txt"),
                            "icon": { "key": "file" },
                            "score": 1.0,
                            "group_id": "files",
                            "availability": { "state": "enabled" }
                        }))
                        .unwrap()
                    })
                    .collect(),
            ),
            ..Default::default()
        })
    }

    let (_window, view) = open_view(cx);
    for (keyboard, keyboard_after_start, movement, follow_first, expected) in [
        (false, false, &[-1][..], false, 0),
        (true, false, &[-1], false, 0),
        (true, false, &[-1, 1], false, 1),
        (true, false, &[], false, 2),
        (true, false, &[], true, 2),
        (false, true, &[], true, 2),
    ] {
        let (page_tx, page_rx) = tokio::sync::oneshot::channel();
        let (follow_tx, follow_rx) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::FileSearch;
                view.file_search.browsing = true;
                view.live_state.session_id = Some(1);
                let mut gate = SnapshotGate::new(1);
                gate.accept_update(&state(1, 2));
                view.live_state.snapshot_gate = Some(gate);
                view.apply_shared_state(state(1, 2), cx);
                view.model.select_row(1);
                view.poll_file_page(page_rx, keyboard, cx);
                if keyboard_after_start {
                    view.select_file_search(1, cx);
                    assert_eq!(view.model.selected, 1);
                }
                view.poll_follow(follow_rx, cx);
                for &direction in movement {
                    view.select_file_search(direction, cx);
                }
            });
        });
        if follow_first {
            follow_tx.send(Ok(state(3, 4))).unwrap();
            cx.run_until_parked();
        }
        page_tx.send(Ok(Some(state(2, 3)))).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert_eq!(view.model.rows.len(), if follow_first { 4 } else { 3 });
            assert_eq!(view.model.selected, expected);
            assert!(!view.file_search.page_in_flight);
        });
    }
}

#[gpui_kit::test]
fn browser_workbench_switches_modes_and_requires_confirm_for_close_tab(cx: &mut TestAppContext) {
    use crate::host::{
        BrowserKind, BrowserTabTarget, BrowserWorkbenchAvailability, BrowserWorkbenchEntryKind,
        BrowserWorkbenchItem, BrowserWorkbenchMode, BrowserWorkbenchViewSnapshot,
    };
    use crate::launcher::BrowserRowAction;

    let (window, view) = open_view(cx);
    window
        .update(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                let route = serde_json::json!({"browser": "chrome", "mode": "tabs"}).to_string();
                view.open_browser_workbench(&route, window, cx);
                assert_eq!(view.screen, Screen::BrowserWorkbench);
                assert_eq!(view.browser.model.browser, BrowserKind::Chrome);
                assert_eq!(view.browser.model.mode, BrowserWorkbenchMode::Tabs);
                let rev = view.browser.model.next_query_revision();
                assert!(view
                    .browser
                    .model
                    .apply_snapshot(BrowserWorkbenchViewSnapshot {
                        revision: rev,
                        browser: BrowserKind::Chrome,
                        mode: BrowserWorkbenchMode::Tabs,
                        query: String::new(),
                        availability: BrowserWorkbenchAvailability::Ready,
                        truncated: false,
                        warnings: vec![],
                        profiles: vec![],
                        selected_profile_id: None,
                        items: vec![BrowserWorkbenchItem {
                            id: "tab:100:1:2".into(),
                            kind: BrowserWorkbenchEntryKind::Tab,
                            browser: BrowserKind::Chrome,
                            title: "Spec".into(),
                            url: "https://example.org/spec".into(),
                            subtitle: "Work · https://example.org/spec".into(),
                            location_label: "Work".into(),
                            profile_id: None,
                            profile_name: None,
                            active: true,
                            incognito: false,
                            visit_count: 0,
                            timestamp_ms: 0,
                            tab_target: Some(BrowserTabTarget {
                                browser: BrowserKind::Chrome,
                                pid: 100,
                                instance_id: "proc:100:1".into(),
                                window_id: "1".into(),
                                tab_id: "2".into(),
                            }),
                        }],
                    }));

                view.toggle_browser_actions(cx);
                assert!(view.browser.model.actions_open);
                view.execute_browser_row_action(BrowserRowAction::CloseTab, cx);
                assert!(!view.browser.model.actions_open);
                assert!(view.browser.model.close_confirmation.is_some());

                view.cancel_close_browser_tab(cx);
                assert!(view.browser.model.close_confirmation.is_none());

                view.select_browser_mode(BrowserWorkbenchMode::Bookmarks, cx);
                assert_eq!(view.browser.model.mode, BrowserWorkbenchMode::Bookmarks);
            });
        })
        .unwrap();
}

#[gpui_kit::test]
fn completed_native_list_hides_from_its_parent_and_ignores_replacement(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    window
        .update(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.presence.presented = true;
                view.open_web_list("old".into(), window, cx);
                view.finish_native_list(Screen::WebList, cx);
                view.open_web_list("new".into(), window, cx);
            });
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.screen, Screen::WebList);
        assert_eq!(view.web_list.model.invocation_id.as_deref(), Some("new"));
        assert!(view.presence.presented);
    });

    window
        .update(cx, |_, _, cx| {
            view.update(cx, |view, cx| view.finish_native_list(Screen::WebList, cx));
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.screen, Screen::Launcher);
        assert!(view.web_list.model.invocation_id.is_none());
        assert!(!view.presence.presented);
    });
}

#[gpui_kit::test]
fn recv_error_clears_auxiliary_panel_task_detail_prefill_and_web_state(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let (aux_tx, aux_rx) = tokio::sync::oneshot::channel();
    let (detail_tx, detail_rx) = tokio::sync::oneshot::channel();
    let (prefill_tx, prefill_rx) = tokio::sync::oneshot::channel();
    let (web_tx, web_rx) = tokio::sync::oneshot::channel();
    let (pkg_tx, pkg_rx) = tokio::sync::oneshot::channel();

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            let row = file_row("f1", "readme.md");
            view.model.rows = vec![row.clone()].into();
            view.model.show_object_actions();
            view.begin_object_panel(&row, window, cx);
            view.poll_auxiliary_state(aux_rx, view.live_state.generation, cx);
        });
    })
    .unwrap();
    drop(aux_tx);
    cx.run_until_parked();

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            assert!(!view.model.object_actions_active);
            assert!(view.object_panel.is_none());
            assert!(view.notice.is_some());

            view.notice = None;
            view.screen = Screen::Tasks;
            let task = crate::host::ExecutionRow {
                id: "task-1".to_owned(),
                title: "Task 1".to_owned(),
                directory: "/tmp".to_owned(),
                command: "echo".to_owned(),
                status: anywhere_protocol::ExecutionSessionStatus::Running,
                output_revision: 0,
                exit_code: None,
                started_at_ms: 0,
                finished_at_ms: None,
                output_truncated: false,
                error: None,
            };
            view.tasks.model.apply_rows(vec![task.clone()]);
            view.tasks.model.apply_detail(crate::host::ExecutionDetail {
                row: task,
                stdout: "stale".into(),
                stderr: "".into(),
            });
            let detail_req = view.tasks.model.begin_detail_request().unwrap();
            view.poll_task_detail(detail_rx, detail_req, "task-1".to_owned(), cx);

            let epoch = view.activation_prefill.begin(true);
            view.activation_prefill.pending = true;
            view.activation_prefill.inflight_captures = Some(Vec::new());
            view.poll_activation_prefill(prefill_rx, epoch, cx);

            view.web_surface.document = Some(crate::host::WebDocument {
                handle: "doc-1".to_owned(),
                origin: "https://plugin.local".to_owned(),
                entry: "index.html".to_owned(),
                title: "Tool".to_owned(),
                builtin: true,
            });
            view.web_surface.state_handle = Some("doc-1".to_owned());
            view.poll_web_state(
                web_rx,
                "doc-1".to_owned(),
                0,
                view.live_state.generation,
                cx,
            );
        });
    });

    drop(detail_tx);
    drop(prefill_tx);
    drop(web_tx);
    cx.run_until_parked();

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            assert!(view.tasks.model.detail.is_none());
            assert!(view.notice.is_some());
            assert!(!view.activation_prefill.pending);
            assert!(view.activation_prefill.inflight_captures.is_none());
            assert!(view.web_surface.state_handle.is_none());
            assert!(view.web_surface.error.is_some());

            view.notice = None;
            view.screen = Screen::WebPackages;
            view.poll_web_packages(pkg_rx, cx);
        });
    });
    drop(pkg_tx);
    cx.run_until_parked();
    cx.update(|cx| assert!(view.read(cx).notice.is_some()));
}

#[gpui_kit::test]
fn poll_screen_host_guards_stale_screens_and_never_clobbers_other_loading(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (stale_tx, stale_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let (active_tx, active_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.shortcuts.catalog_loading = true;
            view.model.loading = true;
            view.live_state.awaiting_query_layout = true;
            view.poll_screen_host(
                stale_rx,
                |this| this.screen == Screen::Tasks,
                |_, (), _| {},
                cx,
            );
            view.screen = Screen::Launcher;
        });
    });
    drop(stale_tx);
    cx.run_until_parked();

    cx.update(|cx| {
        view.update(cx, |view, cx| {
            assert!(view.notice.is_none());
            assert!(view.shortcuts.catalog_loading);
            assert!(view.model.loading);
            assert!(view.live_state.awaiting_query_layout);

            view.screen = Screen::Tasks;
            view.poll_screen_host(
                active_rx,
                |this| this.screen == Screen::Tasks,
                |_, (), _| {},
                cx,
            );
        });
    });
    drop(active_tx);
    cx.run_until_parked();

    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.notice.is_some());
        assert!(view.shortcuts.catalog_loading);
        assert!(view.model.loading);
        assert!(view.live_state.awaiting_query_layout);
    });
}

#[gpui_kit::test]
fn open_settings_retires_active_tool_sessions_and_tasks_refresh(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel();
            view.screen = Screen::Tasks;
            view.tasks.model.refresh_cancel = Some(cancel_tx);
            let tasks_gen = view.tasks.model.refresh_generation;
            assert!(view.open_settings(window, cx));
            assert!(cancel_rx.try_recv().is_ok());
            assert_ne!(view.tasks.model.refresh_generation, tasks_gen);

            view.screen = Screen::BrowserWorkbench;
            view.browser.model.session_id = Some(11);
            let browser_rev = view.browser.model.revision;
            assert!(view.open_settings(window, cx));
            assert!(view.browser.model.session_id.is_none());
            assert_ne!(view.browser.model.revision, browser_rev);

            view.screen = Screen::WebList;
            view.web_list.model.invocation_id = Some("inv".to_owned());
            assert!(view.open_settings(window, cx));
            assert!(view.web_list.model.invocation_id.is_none());

            view.screen = Screen::ApplicationHistory;
            view.app_history.model.session_id = Some(22);
            let history_gen = view.app_history.model.session_generation;
            assert!(view.open_settings(window, cx));
            assert!(view.app_history.model.session_id.is_none());
            assert_ne!(view.app_history.model.session_generation, history_gen);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn open_screen_retires_web_tool_and_prepare_hide_blocks_browser_and_web_list(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    let (browser_tx, browser_rx) = tokio::sync::oneshot::channel::<
        Result<crate::host::BrowserWorkbenchViewSnapshot, String>,
    >();
    let (list_tx, list_rx) = tokio::sync::oneshot::channel::<
        Result<anywhere_protocol::web_plugin::WebListSnapshot, String>,
    >();

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.screen = Screen::WebTool;
            view.web_surface.document = Some(crate::host::WebDocument {
                handle: "web-doc".to_owned(),
                origin: "https://plugin.local".to_owned(),
                entry: "index.html".to_owned(),
                title: "Tool".to_owned(),
                builtin: true,
            });
            view.open_screen(Screen::FileSearch, window, cx);
            assert!(view.web_surface.document.is_none());

            view.screen = Screen::BrowserWorkbench;
            view.browser.model.begin_open(
                crate::host::BrowserKind::Chrome,
                crate::host::BrowserWorkbenchMode::Tabs,
            );
            let rev = view.browser.model.next_query_revision();
            view.poll_browser_query(browser_rx, rev, cx);
            view.prepare_hide(cx);
            assert!(!view.browser.model.loading);
            assert_ne!(view.browser.model.revision, rev);

            view.screen = Screen::WebList;
            view.web_list.model.begin_open("inv-1".to_owned());
            let list_rev = view.web_list.model.next_query_revision();
            view.poll_web_list(list_rx, "inv-1".to_owned(), list_rev, cx);
            view.prepare_hide(cx);
            assert!(!view.web_list.model.loading);
            assert_ne!(view.web_list.model.revision, list_rev);
        });
    })
    .unwrap();

    drop(browser_tx);
    drop(list_tx);
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.browser.model.error.is_none());
        assert!(view.web_list.model.error.is_none());
    });
}

#[gpui_kit::test]
fn start_tasks_refresh_follows_live_executions_and_stops_when_leaving(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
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
    #[cfg(unix)]
    let (program, arguments) = (
        std::path::PathBuf::from("/bin/sh"),
        vec!["-c".to_owned(), "echo hi; sleep 0.2".to_owned()],
    );
    #[cfg(windows)]
    let (program, arguments) = {
        let program = std::env::var_os("COMSPEC")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        (
            program,
            vec![
                "/C".to_owned(),
                "echo hi & ping -n 2 127.0.0.1 > nul".to_owned(),
            ],
        )
    };
    let task_id = live
        .web_runtime()
        .application()
        .start_execution_session_for_test(anywhere_platform::process::ProcessRequest {
            title: "GPUI test task".to_owned(),
            program,
            arguments,
            directory: directory.path().to_path_buf(),
            environment: Default::default(),
        })
        .unwrap();

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.live = Some(live.clone());
            view.open_screen(Screen::Tasks, window, cx);
            assert!(view.tasks.model.refresh_cancel.is_some());
        });
    })
    .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        cx.run_until_parked();
        let has_row = cx.update(|cx| {
            view.read(cx)
                .tasks
                .model
                .rows
                .iter()
                .any(|row| row.id == task_id)
        });
        if has_row {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.tasks.model.rows.iter().any(|row| row.id == task_id));
            view.open_screen(Screen::Launcher, window, cx);
            assert!(view.tasks.model.refresh_cancel.is_none());
        });
    })
    .unwrap();
    let _ = live
        .web_runtime()
        .application()
        .stop_execution_session(&task_id);
}
