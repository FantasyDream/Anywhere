use super::*;

fn task_row(id: &str) -> crate::host::ExecutionRow {
    crate::host::ExecutionRow {
        id: id.to_owned(),
        title: format!("Build task-{id}"),
        directory: "/synthetic/project".to_owned(),
        command: "synthetic build".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Running,
        output_revision: 0,
        exit_code: None,
        started_at_ms: 0,
        finished_at_ms: None,
        output_truncated: false,
        error: None,
    }
}

#[gpui_kit::test]
fn failed_icons_are_cached_instead_of_becoming_immediately_requestable(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for outcome in 0..2 {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                let _ = view.icons.cache.clear();
                view.icons.requested.insert(
                    "application".to_owned(),
                    ApplicationIconRequest {
                        ticket: 1,
                        cache_key: "identity".to_owned(),
                    },
                );
                view.poll_application_icon(
                    receiver,
                    "application".to_owned(),
                    "identity".to_owned(),
                    1,
                    cx,
                );
            });
        });
        if outcome == 0 {
            let _ = sender.send(None);
        } else {
            drop(sender);
        }
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert!(view.icons.cache.contains("identity"));
            assert!(view.icons.requested.is_empty());
            assert!(view.notice.is_none());
        });
    }
}

#[test]
fn an_empty_task_filter_result_has_no_executable_selection() {
    let mut tasks = TasksPageModel::default();
    tasks.apply_rows(vec![task_row("a"), task_row("b")]);
    let request = tasks.begin_detail_request().unwrap();
    tasks.set_filter("no matching task".to_owned());
    assert!(tasks.visible_indices().is_empty());
    assert!(tasks.selected_row().is_none());
    assert!(!tasks.finish_detail_request(request));
    assert!(tasks.detail.is_none());
    tasks.set_filter("build task-b".to_owned());
    assert_eq!(tasks.selected_row().map(|row| row.id.as_str()), Some("b"));
}

#[test]
fn task_detail_clones_share_output_without_changing_whitespace_or_unicode() {
    let stdout = "  中文\n\tvalue\n".repeat(3_000);
    let stderr = "  error\n\t原因\n".repeat(2_000);
    let detail = crate::host::ExecutionDetail {
        row: task_row("shared-output"),
        stdout: stdout.clone().into(),
        stderr: stderr.clone().into(),
    };
    let clone = detail.clone();
    assert_eq!(clone.stdout.as_str(), stdout);
    assert_eq!(clone.stderr.as_str(), stderr);
    assert_eq!(clone.stdout.as_ptr(), detail.stdout.as_ptr());
    assert_eq!(clone.stderr.as_ptr(), detail.stderr.as_ptr());
}

#[gpui_kit::test]
fn pending_task_selection_waits_until_the_task_appears(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.tasks.model.pending_selection = Some("new".to_owned());
            view.apply_tasks_rows(vec![task_row("old")], cx);
            assert_eq!(view.tasks.model.pending_selection.as_deref(), Some("new"));
            view.apply_tasks_rows(vec![task_row("old"), task_row("new")], cx);
            assert_eq!(
                view.tasks.model.selected_row().map(|row| row.id.as_str()),
                Some("new")
            );
            assert!(view.tasks.model.pending_selection.is_none());
        });
    });
}

#[gpui_kit::test]
fn selecting_an_existing_task_reveals_it_through_a_previous_filter(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.tasks.set_input_value("task-old", window, cx);
            view.tasks.model.set_filter("task-old".to_owned());
            view.apply_tasks_rows(vec![task_row("old"), task_row("new")], cx);
            assert_eq!(view.tasks.model.visible_indices().as_ref(), &[0]);
            view.select_execution("new".to_owned(), cx);
            assert_eq!(
                view.tasks.model.selected_row().map(|row| row.id.as_str()),
                Some("new")
            );
            assert!(view.tasks.model.pending_selection.is_none());
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(view.read(cx).tasks.input_value(cx).is_empty());
        assert_eq!(
            view.read(cx)
                .tasks
                .model
                .selected_row()
                .map(|row| row.id.as_str()),
            Some("new")
        );
    });
}

#[gpui_kit::test]
fn manual_task_navigation_cancels_an_older_pending_selection(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for method in 0..3 {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::Tasks;
                view.tasks
                    .model
                    .apply_rows(vec![task_row("old"), task_row("other")]);
                view.tasks.model.pending_selection = Some("new".to_owned());
                match method {
                    0 => view.select_task_row(0, window, cx),
                    1 => view.handle_key("down", KeyModifiers::default(), window, cx),
                    _ => view.tasks.test_input().update(cx, |input, cx| {
                        input.set_value("old", window, cx);
                        cx.emit(InputEvent::Change);
                    }),
                }
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                assert!(
                    view.tasks.model.pending_selection.is_none(),
                    "manual route {method}"
                );
                view.apply_tasks_rows(
                    vec![task_row("old"), task_row("other"), task_row("new")],
                    cx,
                );
                assert_ne!(
                    view.tasks.model.selected_row().map(|row| row.id.as_str()),
                    Some("new")
                );
            });
        });
    }
}

#[gpui_kit::test]
fn stale_icon_failure_does_not_settle_a_newer_request(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.poll_application_icon(
                receiver,
                "app".to_owned(),
                "old identity".to_owned(),
                1,
                cx,
            );
            view.icons.requested.insert(
                "app".to_owned(),
                ApplicationIconRequest {
                    ticket: 2,
                    cache_key: "new identity".to_owned(),
                },
            );
        });
    });
    let _ = sender.send(None);
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.icons.requested["app"].ticket, 2);
        assert!(!view.icons.cache.contains("old identity"));
        assert!(!view.icons.cache.contains("new identity"));
    });
}

#[gpui_kit::test]
fn icon_requests_pause_when_the_launcher_is_hidden_or_showing_a_tool(cx: &mut TestAppContext) {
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
    let (_window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.live = Some(live);
            let mut row = file_row("synthetic-app", "Synthetic App");
            row.kind = CandidateKind::Application;
            view.model.rows = vec![row].into();
            for (screen, presented) in [
                (Screen::Launcher, false),
                (Screen::Settings, true),
                (Screen::ClipboardShelf, true),
            ] {
                view.screen = screen;
                view.presence.presented = presented;
                view.request_application_icons(cx);
                assert!(view.icons.requested.is_empty());
            }
            view.screen = Screen::Launcher;
            view.presence.presented = true;
            view.request_application_icons(cx);
            assert_eq!(view.icons.requested.len(), 1);
        });
    });
}

#[gpui_kit::test]
fn task_output_updates_do_not_scroll_the_sidebar_away_from_the_user(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let rows = (0..30)
        .map(|index| task_row(&index.to_string()))
        .collect::<Vec<_>>();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.kind = ViewKind::Tasks;
            view.apply_tasks_rows(rows.clone(), cx);
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(920.), px(600.)));
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, _| {
            view.tasks
                .scroll_base()
                .set_offset(gpui_kit::point(px(0.), px(-500.)));
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            let offset = view.tasks.scroll_base().offset();
            assert!(offset.y < px(0.));
            let mut next = rows;
            next[0].output_revision += 1;
            view.apply_tasks_rows(next, cx);
            assert_eq!(
                view.tasks.model.selected_row().map(|row| row.id.as_str()),
                Some("0")
            );
        });
    });
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(view.read(cx).tasks.scroll_base().offset().y, px(-500.));
    })
    .unwrap();
}

#[gpui_kit::test]
fn file_search_empty_filter_recovery_preserves_input_and_exposes_scan_status(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    let state = |finished, issue_count| anywhere_protocol::LauncherState {
        input: "invoice".into(),
        revision: 4,
        file_search: Some(Box::new(anywhere_protocol::FileSearchProgress {
            finished,
            issue_count,
            ..Default::default()
        })),
        ..Default::default()
    };
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.model.loading = true;
            view.model.rows.clear();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("file-search-initial-loading").is_some());
        assert!(window.try_find("file-search-summary").is_none());
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.file_search.filter = FileSearchFilter::Pdf;
            view.model.apply(state(false, 2));
            view.search_input()
                .update(cx, |input, cx| input.set_value("invoice", window, cx));
            cx.notify();
        });
        window.render_frame(cx);
        let summary = window.find("file-search-summary");
        assert_eq!(summary.role(), Some(gpui_kit::Role::Status));
        let label = summary.label().unwrap();
        assert!(label.contains("2 issues"));
        assert!(!label.contains("0"));
        assert!(window.try_find("file-search-initial-loading").is_none());
        assert!(window.try_find("file-search-all-types").is_none());
        view.update(cx, |view, cx| {
            view.model.apply(state(true, 0));
            cx.notify();
        });
        window.render_frame(cx);
        window.click("file-search-all-types", cx);
        assert_eq!(view.read(cx).file_search.filter, FileSearchFilter::All);
        assert_eq!(view.read(cx).model.query, "invoice");
        view.update(cx, |view, cx| {
            assert!(view.active_editor_focused(window, cx))
        });
        window.render_frame(cx);
        assert!(window.try_find("file-search-all-types").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn selecting_active_file_filter_preserves_the_browsed_row(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.model.rows = vec![file_row("one", "One.pdf"), file_row("two", "Two.pdf")].into();
            view.file_search.filter = FileSearchFilter::Pdf;
            view.file_search.browsing = true;
            view.model.select_row(1);
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("file-search-controls").is_some());
        view.update(cx, |view, cx| {
            view.select_file_filter(FileSearchFilter::Pdf, cx)
        });
        let view = view.read(cx);
        assert!(view.file_search.browsing);
        assert_eq!(view.model.selection_id(), Some("two"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_disabled_menu_row_does_not_open_the_selected_menu_or_dismiss_a_notice(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let mut menu = file_row("menu:parent", "Menu");
            menu.is_menu = true;
            menu.menu_path = vec!["Menu".into()];
            let mut disabled = menu.clone();
            disabled.id = "unavailable".into();
            disabled.enabled = false;
            view.model.rows = vec![menu, disabled].into();
            view.set_notice("Unavailable", components::NoticeKind::Warning);
            cx.notify();
        });
        window.render_frame(cx);
        window.click("candidate-1", cx);
        let view = view.read(cx);
        assert_eq!(view.model.selection_id(), Some("menu:parent"));
        assert!(view.model.menu_path().is_none());
        assert_eq!(view.notice.as_deref(), Some("Unavailable"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn file_filter_reflows_and_rows_grow_with_reading_size(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.model.rows = vec![file_row("one", "同名文件.pdf")].into();
            view.file_search.browsing = true;
            cx.notify();
        });
    });
    for width in [519., 520., 521.] {
        sync_test_viewport(cx, window, gpui_kit::size(px(width), px(500.)));
        cx.update_window(window, |_, window, _| {
            let header = window.find("file-search-header").bounds();
            let filter = window.find("file-search-controls").bounds();
            assert_eq!(filter.top() >= header.bottom(), width < 520.);
        })
        .unwrap();
    }
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.preferences.ui_text_scale = UiTextScale::Largest;
            cx.notify();
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(416.), px(500.)));
    cx.update_window(window, |_, window, _| {
        let row = window.find("candidate-0").bounds();
        let title = window.find("candidate-0-title").bounds();
        let primary = window.find("candidate-0-primary").bounds();
        assert_eq!(row.size.height, px(73.));
        assert!(title.right() <= primary.left());
        assert!(primary.right() <= window.viewport_size().width);
    })
    .unwrap();
}

#[gpui_kit::test]
fn object_panel_keeps_parent_query_when_reflowing_and_closing(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.model.set_query("report".into());
            set_input_value(view.search_input(), "report", window, cx);
            view.model.rows = vec![file_row("one", "report.pdf")].into();
            view.file_search.browsing = true;
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(600.)));
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let target = view.model.selected_row().unwrap().into_owned();
            view.begin_object_panel(&target, window, cx);
            view.model.show_object_actions();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("object-actions-popup").is_some());
    })
    .unwrap();

    sync_test_viewport(cx, window, gpui_kit::size(px(416.), px(500.)));
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find("object-actions-popup").is_none());
        assert!(window.try_find("object-action-query").is_some());
        let query = view.read(cx).object_panel.as_ref().unwrap().input.clone();
        query.update(cx, |input, cx| input.set_value("copy", window, cx));
    })
    .unwrap();
    dispatch_shortcut(cx, window, "escape");
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.model.object_actions_active);
        assert_eq!(view.model.query, "report");
        assert_eq!(view.search_input().read(cx).value().as_ref(), "report");
    });
}

#[gpui_kit::test]
fn regular_row_title_weight_and_highlight_weight_are_distinct(_cx: &mut TestAppContext) {
    assert_eq!(
        components::RowDensity::Regular.title_weight(),
        FontWeight::MEDIUM
    );
    assert_eq!(
        components::RowDensity::Compact.title_weight(),
        FontWeight::MEDIUM
    );
    assert_ne!(
        components::RowDensity::Regular.title_weight(),
        FontWeight::BOLD
    );
}

fn clipboard_snapshot(items: Vec<crate::host::ClipboardItem>) -> crate::host::ClipboardSnapshot {
    let count = items.len() as u32;
    crate::host::ClipboardSnapshot {
        recording: true,
        recording_enabled: true,
        available: true,
        paused_until_ms: None,
        retention_days: 7,
        storage_usage: Some((count, count)),
        notice: None,
        items,
    }
}

#[gpui_kit::test]
fn shelf_rows_keep_two_action_buttons_and_delete_modal_traps_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.clipboard.model.status = Some(clipboard_snapshot(
                (1..=2)
                    .map(|id| crate::host::ClipboardItem {
                        id,
                        summary: format!("Clip entry {id}"),
                        kind: "text".into(),
                        copied_at_ms: 0,
                        byte_count: 16,
                    })
                    .collect(),
            ));
            view.clipboard.model.browsing = true;
            view.clipboard.focus_input(window, cx);
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(480.), px(520.)));
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find("shelf-more-1").is_some());
        assert!(window.try_find("shelf-copy-1").is_some());
        assert!(window.try_find("shelf-preview-1").is_none());
        view.update(cx, |view, cx| {
            view.request_delete_clipboard_item(1, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.clipboard.controls.delete_return_focus.is_some());
    });
    dispatch_shortcut(cx, window, "tab");
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.delete_confirm_selected);
        assert!(view
            .clipboard
            .controls
            .delete_confirm_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window)));
    })
    .unwrap();
    dispatch_shortcut(cx, window, "left");
    dispatch_shortcut(cx, window, "a");
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.delete_confirm_selected);
        assert_eq!(view.clipboard.model.delete_pending, Some(1));
        assert_eq!(view.clipboard.model.query, "");
    });
    dispatch_shortcut(cx, window, "space");
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.delete_pending.is_none());
        assert!(view.clipboard.has_focus(window, cx));
    })
    .unwrap();
}

#[gpui_kit::test]
fn object_panel_preview_navigates_and_restores_parent_scroll_and_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::FileSearch;
            view.model.set_query("item".into());
            set_input_value(view.search_input(), "item", window, cx);
            view.model.rows = (0..20)
                .map(|i| file_row(&format!("id-{i}"), &format!("item-{i}.pdf")))
                .collect();
            view.model.select_row(10);
            view.file_search.browsing = true;
            view.scrolls
                .file_search_base()
                .set_offset(gpui_kit::point(px(0.), px(-120.)));
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(520.)));
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let target = view.model.selected_row().unwrap().into_owned();
            view.begin_object_panel(&target, window, cx);
            view.model.show_object_actions();
            view.model.rows = vec![file_row("open", "Open")].into();
            if let Some(panel) = view.object_panel.as_mut() {
                panel.ready = true;
            }
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("object-action-preview").is_some());
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.handle_key("down", KeyModifiers::default(), window, cx);
            assert!(view.object_panel.as_ref().unwrap().preview_selected);
            view.model.set_object_action_query("open".into());
            view.sync_object_panel_selection();
            assert!(!view.object_panel.as_ref().unwrap().preview_selected);
            view.close_object_panel(window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        let restored = view.update(cx, |view, cx| {
            assert!(!view.model.object_actions_active);
            assert_eq!(view.model.query, "item");
            assert!(view.scrolls.file_search_base().offset().y < px(-100.));
            view.active_editor_focused(window, cx)
        });
        assert!(restored);
    })
    .unwrap();
}

#[gpui_kit::test]
fn launcher_search_header_collapses_progressively_without_a_close_button(cx: &mut TestAppContext) {
    let _directory = tempfile::tempdir().unwrap();
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            _directory.path().join("data"),
            _directory.path().join("plugins"),
        ),
    )
    .unwrap();
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.input_mode = InputMode::Search;
            cx.notify();
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find("launcher-search-input-slot").is_some());
        assert!(window.try_find("launcher-mode-toggle").is_some());
        assert!(window.try_find("launcher-escape").is_none());
        view.update(cx, |view, cx| {
            view.live = Some(Arc::new(live));
            view.preferences.file_search_enabled = true;
            view.input_mode = InputMode::Search;
            view.model.set_query("code".into());
            set_input_value(view.search_input(), "code", window, cx);
            view.model.rows = vec![file_row("code", "Code")].into();
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find("launcher-search-files").is_some());
        assert_eq!(view.read(cx).search_header_layout, SearchHeaderLayout::Full);
        view.update(cx, |view, cx| {
            view.preferences.ui_text_scale = UiTextScale::Largest;
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(560.), px(240.)));
    cx.update_window(window, |_, window, cx| {
        assert!(window.try_find("launcher-search-files").is_some());
        assert_eq!(
            view.read(cx).search_header_layout,
            SearchHeaderLayout::CompactButton
        );
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(480.), px(240.)));
    cx.update(|cx| {
        assert_eq!(
            view.read(cx).search_header_layout,
            SearchHeaderLayout::Wrapped
        );
    });
}

#[gpui_kit::test]
fn narrow_clipboard_uses_600px_threshold_and_detail_modal(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.status =
                Some(clipboard_snapshot(vec![crate::host::ClipboardItem {
                    id: 1,
                    summary: "Details sample".into(),
                    kind: "text".into(),
                    copied_at_ms: 0,
                    byte_count: 14,
                }]));
            cx.notify();
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(599.), px(500.)));
    cx.update_window(window, |_, _window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.clipboard.controls.narrow_layout);
            view.clipboard.model.action_target = Some(1);
            view.execute_clipboard_action(4, cx);
        });
        cx.notify(view.entity_id());
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("clipboard-detail-modal").is_some());
    })
    .unwrap();
    dispatch_shortcut(cx, window, "escape");
    cx.update_window(window, |_, window, cx| {
        assert!(!view.read(cx).clipboard.controls.detail_overlay_open);
        assert!(window.try_find("clipboard-detail-modal").is_none());
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(600.), px(500.)));
    cx.update(|cx| {
        assert!(!view.read(cx).clipboard.controls.narrow_layout);
    });
}

#[gpui_kit::test]
fn tasks_selected_row_uses_accessible_selected_foreground(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.preferences.ui_text_scale = UiTextScale::Largest;
            view.tasks.model.rows = vec![task_row("one")];
            cx.notify();
        });
        window.render_frame(cx);
        assert_ne!(
            theme::result_detail_ink(true),
            theme::result_detail_ink(false)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn f6_cycles_focus_regions_and_escape_returns_to_editor(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.focus_launcher_input(window, cx);
        });
        window.render_frame(cx);
        assert!(view.update(cx, |view, cx| view.active_editor_focused(window, cx)));
    })
    .unwrap();
    dispatch_shortcut(cx, window, "f6");
    cx.update_window(window, |_, window, cx| {
        let focused = view.update(cx, |view, cx| view.active_editor_focused(window, cx));
        assert!(!focused);
        assert!(view.read(cx).presence.presented);
    })
    .unwrap();
    dispatch_shortcut(cx, window, "escape");
    cx.update_window(window, |_, window, cx| {
        let focused = view.update(cx, |view, cx| view.active_editor_focused(window, cx));
        assert!(view.read(cx).presence.presented);
        assert!(focused);
    })
    .unwrap();

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| view.open_settings(window, cx));
    })
    .unwrap();
    sync_test_viewport(cx, window, gpui_kit::size(px(760.), px(520.)));
    dispatch_shortcut(cx, window, "f6");
    cx.update_window(window, |_, window, cx| {
        let view = view.read(cx);
        assert!(view
            .settings_editor
            .controls()
            .sidebar_focus
            .is_focused(window));
    })
    .unwrap();
}
