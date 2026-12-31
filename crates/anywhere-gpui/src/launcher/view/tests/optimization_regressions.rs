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
        update_view(cx, &view, |view, cx| {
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
        if outcome == 0 {
            let _ = sender.send(None);
        } else {
            drop(sender);
        }
        cx.run_until_parked();
        read_view(cx, &view, |view, _| {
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
    update_view(cx, &view, |view, cx| {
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
}

#[gpui_kit::test]
fn selecting_an_existing_task_reveals_it_through_a_previous_filter(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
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
        update_view_in_window(cx, window, &view, |view, cx, window| {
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
        cx.run_until_parked();
        update_view(cx, &view, |view, cx| {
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
    }
}

#[gpui_kit::test]
fn stale_icon_failure_does_not_settle_a_newer_request(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    update_view(cx, &view, |view, cx| {
        view.poll_application_icon(receiver, "app".to_owned(), "old identity".to_owned(), 1, cx);
        view.icons.requested.insert(
            "app".to_owned(),
            ApplicationIconRequest {
                ticket: 2,
                cache_key: "new identity".to_owned(),
            },
        );
    });
    let _ = sender.send(None);
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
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
    update_view(cx, &view, |view, cx| {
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
}

#[gpui_kit::test]
fn task_output_updates_do_not_scroll_the_sidebar_away_from_the_user(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let rows = (0..30)
        .map(|index| task_row(&index.to_string()))
        .collect::<Vec<_>>();
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::Tasks;
        view.kind = ViewKind::Tasks;
        view.apply_tasks_rows(rows.clone(), cx);
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(920.), px(600.)));
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, _| {
            view.tasks
                .scroll_base()
                .set_offset(gpui_kit::point(px(0.), px(-500.)));
        });
        window.render_frame(cx);
    });
    update_view(cx, &view, |view, cx| {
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
    cx.run_until_parked();
    render_and_update(cx, window, |_window, cx| {
        assert_eq!(view.read(cx).tasks.scroll_base().offset().y, px(-500.));
    });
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
    update_window(cx, window, |window, cx| {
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
    });
}

#[gpui_kit::test]
fn selecting_active_file_filter_preserves_the_browsed_row(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_window(cx, window, |window, cx| {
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
    });
}

#[gpui_kit::test]
fn a_disabled_menu_row_does_not_open_the_selected_menu_or_dismiss_a_notice(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    update_window(cx, window, |window, cx| {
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
    });
}

#[gpui_kit::test]
fn file_results_include_the_filename_in_the_accessible_path(cx: &mut TestAppContext) {
    let (_, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        let mut row = file_row("one", "同名文件.pdf");
        for parent in ["fixtures", "fixtures/archive"] {
            row.subtitle = Some(parent.into());
            let display = candidate_row::candidate_row_display(
                &mut view.icons.cache,
                &row,
                Screen::FileSearch,
                false,
                false,
            );
            let expected = std::path::Path::new(parent).join(row.title.as_ref());
            assert_eq!(display.raw_subtitle_tooltip.as_deref(), expected.to_str());
            assert!(display
                .display_subtitle
                .as_deref()
                .unwrap()
                .ends_with("同名文件.pdf"));
            assert!(display.source_label.is_none());
        }
        row.enabled = false;
        row.subtitle = Some("Unavailable".into());
        let display = candidate_row::candidate_row_display(
            &mut view.icons.cache,
            &row,
            Screen::FileSearch,
            false,
            false,
        );
        assert_eq!(display.display_subtitle.as_deref(), Some("Unavailable"));
    });
}

#[gpui_kit::test]
fn file_filter_reflows_and_rows_grow_with_reading_size(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::FileSearch;
        let mut row = file_row("one", "同名文件.pdf");
        row.subtitle = Some("/fixtures".into());
        view.model.rows = vec![row].into();
        view.file_search.browsing = true;
        cx.notify();
    });
    for width in [519., 520., 521., 874.] {
        sync_test_viewport(cx, window, gpui_kit::size(px(width), px(500.)));
        update_window(cx, window, |window, _| {
            let header = window.find("file-search-header").bounds();
            let filter = window.find("file-search-controls").bounds();
            assert_eq!(filter.top() >= header.bottom(), width < 520.);
            let title = window.find("candidate-0-title").bounds();
            let location = window.find("candidate-0-subtitle").bounds();
            assert!(location.size.width > px(0.));
            assert!(location.top() >= title.bottom());
            assert_eq!(location.left(), title.left());
            assert!(location.right() <= window.find("candidate-0-preview").bounds().left());
        });
    }
    update_view(cx, &view, |view, cx| {
        view.preferences.ui_text_scale = UiTextScale::Largest;
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(416.), px(500.)));
    update_window(cx, window, |window, _| {
        let row = window.find("candidate-0").bounds();
        let title = window.find("candidate-0-title").bounds();
        let preview = window.find("candidate-0-preview").bounds();
        assert_eq!(row.size.height, px(70.));
        assert!(title.right() <= preview.left());
        assert!(preview.right() <= window.viewport_size().width);
    });
}

#[gpui_kit::test]
fn object_panel_keeps_parent_query_when_reflowing_and_closing(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::FileSearch;
        view.model.set_query("report".into());
        set_input_value(view.search_input(), "report", window, cx);
        view.model.rows = vec![file_row("one", "report.pdf")].into();
        view.file_search.browsing = true;
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(600.)));
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            let target = view.model.selected_row().unwrap().into_owned();
            view.begin_object_panel(&target, window, cx);
            view.model.show_object_actions();
            cx.notify();
        });
        window.render_frame(cx);
        assert!(window.try_find("object-actions-popup").is_some());
    });

    sync_test_viewport(cx, window, gpui_kit::size(px(416.), px(500.)));
    update_window(cx, window, |window, cx| {
        assert!(window.try_find("object-actions-popup").is_none());
        assert!(window.try_find("object-action-query").is_some());
        let query = view.read(cx).object_panel.as_ref().unwrap().input.clone();
        query.update(cx, |input, cx| input.set_value("copy", window, cx));
    });
    dispatch_shortcut(cx, window, "escape");
    read_view(cx, &view, |view, cx| {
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
    update_view_in_window(cx, window, &view, |view, cx, window| {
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
    sync_test_viewport(cx, window, gpui_kit::size(px(480.), px(520.)));
    update_window(cx, window, |window, cx| {
        assert!(window.try_find("shelf-actions-1").is_some());
        assert!(window.try_find("clipboard-shelf-footer").is_none());
        assert!(window.try_find("shelf-preview-1").is_none());
        view.update(cx, |view, cx| {
            view.request_delete_clipboard_item(1, cx);
        });
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert!(view.clipboard.controls.delete_return_focus.is_some());
    });
    dispatch_shortcut(cx, window, "tab");
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.delete_confirm_selected);
        assert!(view
            .clipboard
            .controls
            .delete_confirm_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window)));
    });
    dispatch_shortcut(cx, window, "left");
    dispatch_shortcut(cx, window, "a");
    read_view(cx, &view, |view, _| {
        assert!(!view.clipboard.model.delete_confirm_selected);
        assert_eq!(view.clipboard.model.delete_pending, Some(1));
        assert_eq!(view.clipboard.model.query, "");
    });
    dispatch_shortcut(cx, window, "space");
    cx.run_until_parked();
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.delete_pending.is_none());
        assert!(view.clipboard.has_focus(window, cx));
    });
}

#[gpui_kit::test]
fn object_panel_preview_navigates_and_restores_parent_scroll_and_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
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
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(520.)));
    update_window(cx, window, |window, cx| {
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
    });
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.handle_key("down", KeyModifiers::default(), window, cx);
        assert!(view.object_panel.as_ref().unwrap().preview_selected);
        view.model.set_object_action_query("open".into());
        view.sync_object_panel_selection();
        assert!(!view.object_panel.as_ref().unwrap().preview_selected);
        view.close_object_panel(window, cx);
    });
    cx.run_until_parked();
    update_window(cx, window, |window, cx| {
        let restored = view.update(cx, |view, cx| {
            assert!(!view.model.object_actions_active);
            assert_eq!(view.model.query, "item");
            assert!(view.scrolls.file_search_base().offset().y < px(-100.));
            view.active_editor_focused(window, cx)
        });
        assert!(restored);
    });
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
    update_view(cx, &view, |view, cx| {
        view.input_mode = InputMode::Search;
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    update_window(cx, window, |window, cx| {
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
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    update_window(cx, window, |window, cx| {
        assert!(window.try_find("launcher-search-files").is_some());
        assert_eq!(view.read(cx).search_header_layout, SearchHeaderLayout::Full);
        view.update(cx, |view, cx| {
            view.preferences.ui_text_scale = UiTextScale::Largest;
            cx.notify();
        });
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(560.), px(240.)));
    update_window(cx, window, |window, cx| {
        assert!(window.try_find("launcher-search-files").is_some());
        assert_eq!(
            view.read(cx).search_header_layout,
            SearchHeaderLayout::CompactButton
        );
    });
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
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::Clipboard;
        view.clipboard.model.status = Some(clipboard_snapshot(vec![crate::host::ClipboardItem {
            id: 1,
            summary: "Details sample".into(),
            kind: "text".into(),
            copied_at_ms: 0,
            byte_count: 14,
        }]));
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(599.), px(500.)));
    update_window(cx, window, |_window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.clipboard.controls.narrow_layout);
            view.clipboard.model.action_target = Some(1);
            view.execute_clipboard_action_kind(
                crate::launcher::view::clipboard::ClipboardActionKind::Details,
                cx,
            );
        });
        cx.notify(view.entity_id());
    });
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("clipboard-detail-modal").is_some());
    });
    dispatch_shortcut(cx, window, "escape");
    update_window(cx, window, |window, cx| {
        assert!(!view.read(cx).clipboard.controls.detail_overlay_open);
        assert!(window.try_find("clipboard-detail-modal").is_none());
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(600.), px(500.)));
    cx.update(|cx| {
        assert!(!view.read(cx).clipboard.controls.narrow_layout);
    });
}

#[gpui_kit::test]
fn tasks_selected_row_uses_accessible_selected_foreground(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_window(cx, window, |window, cx| {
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
    });
}

#[gpui_kit::test]
fn f6_cycles_focus_regions_and_escape_returns_to_editor(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(220.)));
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.focus_launcher_input(window, cx);
        });
        window.render_frame(cx);
        assert!(view.update(cx, |view, cx| view.active_editor_focused(window, cx)));
    });
    dispatch_shortcut(cx, window, "f6");
    update_window(cx, window, |window, cx| {
        let focused = view.update(cx, |view, cx| view.active_editor_focused(window, cx));
        assert!(!focused);
        assert!(view.read(cx).presence.presented);
    });
    dispatch_shortcut(cx, window, "escape");
    update_window(cx, window, |window, cx| {
        let focused = view.update(cx, |view, cx| view.active_editor_focused(window, cx));
        assert!(view.read(cx).presence.presented);
        assert!(focused);
    });

    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| view.open_settings(window, cx));
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(760.), px(520.)));
    dispatch_shortcut(cx, window, "f6");
    update_window(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view
            .settings_editor
            .controls()
            .sidebar_focus
            .is_focused(window));
    });
}

fn open_test_live_runtime() -> (tempfile::TempDir, Arc<crate::host::LiveLauncher>) {
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        crate::host::LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    (directory, live)
}

#[gpui_kit::test]
fn auxiliary_windows_skip_full_settings_and_main_window_loads_settings_lazily(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let (_dir, live) = open_test_live_runtime();
    let before_aux = live.settings_diagnostics();
    assert_eq!(before_aux.snapshot_reads, 0);
    assert_eq!(before_aux.preferences_reads, 0);

    let shelf_live = live.clone();
    let (_shelf_win, shelf_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::clipboard_shelf(window, cx, shelf_live, Locale::En))
    });
    let tasks_live = live.clone();
    let (_tasks_win, tasks_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::tasks_window(window, cx, tasks_live, Locale::En))
    });
    let after_aux = live.settings_diagnostics();
    assert_eq!(after_aux.snapshot_reads, 0);
    assert_eq!(after_aux.preferences_reads, 0);
    assert!(after_aux.presentation_reads >= 4);
    cx.update(|cx| {
        assert!(shelf_view.read(cx).settings_editor.controls.is_none());
        assert!(shelf_view.read(cx).shortcuts.controls.is_none());
        assert!(tasks_view.read(cx).settings_editor.controls.is_none());
        assert!(tasks_view.read(cx).shortcuts.controls.is_none());
    });

    let main_live = live.clone();
    let (main_win, main_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::live(window, cx, main_live, Locale::En))
    });
    let after_main_build = live.settings_diagnostics();
    assert_eq!(after_main_build.snapshot_reads, 0);
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert!(!view.settings_editor.initialized);
        assert!(view.settings_editor.controls.is_none());
        assert!(view.shortcuts.controls.is_none());
    });

    update_window(cx, main_win, |window, cx| {
        assert!(main_view.update(cx, |view, cx| view.open_settings(window, cx)));
    });
    let after_open_settings = live.settings_diagnostics();
    assert_eq!(after_open_settings.snapshot_reads, 1);
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert!(view.settings_editor.initialized);
        assert!(view.settings_editor.controls.is_some());
        assert!(view.shortcuts.controls.is_some());
    });

    // Closing while saving or close_pending must not unload controls or lose the draft.
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            view.settings_editor.model.saving = true;
            view.settings_editor.draft.launch_at_login = !view.preferences.launch_at_login;
            assert!(!view.request_settings_exit(SettingsExitIntent::Close, window, cx));
            assert!(view.settings_editor.close_pending);
            assert!(view.settings_editor.controls.is_some());
            view.settings_editor.model.saving = false;
            view.cancel_settings_close_prompt(window, cx);
            view.discard_settings(window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert_eq!(view.screen, Screen::Launcher);
        assert!(!view.settings_editor.initialized);
        assert!(view.settings_editor.controls.is_none());
        assert!(view.shortcuts.controls.is_none());
    });
}

#[gpui_kit::test]
fn three_windows_coordinate_presentation_updates_save_failures_and_reopen(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let (_dir, live) = open_test_live_runtime();
    let open_main = |cx: &mut TestAppContext, live: Arc<crate::host::LiveLauncher>| {
        open_hidden_window(cx, move |window, cx| {
            cx.new(|cx| LauncherView::live(window, cx, live, Locale::En))
        })
    };
    let open_shelf = |cx: &mut TestAppContext, live: Arc<crate::host::LiveLauncher>| {
        open_hidden_window(cx, move |window, cx| {
            cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live, Locale::En))
        })
    };
    let open_tasks = |cx: &mut TestAppContext, live: Arc<crate::host::LiveLauncher>| {
        open_hidden_window(cx, move |window, cx| {
            cx.new(|cx| LauncherView::tasks_window(window, cx, live, Locale::En))
        })
    };

    let (main_win, main_view) = open_main(cx, live.clone());
    let (shelf_win, shelf_view) = open_shelf(cx, live.clone());
    let (tasks_win, tasks_view) = open_tasks(cx, live.clone());

    let mut updated_prefs = live.preferences().unwrap();
    updated_prefs.ui_language = crate::host::UiLanguage::Zh;
    updated_prefs.ui_text_scale = crate::host::UiTextScale::Largest;
    let snapshot_reads_before = live.settings_diagnostics().snapshot_reads;

    update_window(cx, shelf_win, |window, cx| {
        shelf_view.update(cx, |view, cx| {
            view.update_tool_presentation(
                locale_for_language(updated_prefs.ui_language),
                updated_prefs.ui_text_scale,
                window,
                cx,
            );
        });
    });
    update_window(cx, tasks_win, |window, cx| {
        tasks_view.update(cx, |view, cx| {
            view.update_tool_presentation(
                locale_for_language(updated_prefs.ui_language),
                updated_prefs.ui_text_scale,
                window,
                cx,
            );
        });
    });
    assert_eq!(
        live.settings_diagnostics().snapshot_reads,
        snapshot_reads_before
    );
    cx.update(|cx| {
        assert_eq!(shelf_view.read(cx).locale(), Locale::Zh);
        assert_eq!(tasks_view.read(cx).locale(), Locale::Zh);
        assert_eq!(
            shelf_view.read(cx).preferences.ui_text_scale,
            crate::host::UiTextScale::Largest
        );
        assert_eq!(
            tasks_view.read(cx).preferences.ui_text_scale,
            crate::host::UiTextScale::Largest
        );
    });

    // Save failure in Main preserves draft and does not unload settings.
    let (fail_sender, fail_receiver) = tokio::sync::oneshot::channel();
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            assert!(view.open_settings(window, cx));
            view.settings_editor.draft.launch_at_login = !view.preferences.launch_at_login;
            let op = view.begin_settings_operation();
            view.poll_settings_snapshot(fail_receiver, op, cx);
        });
    });
    fail_sender
        .send(Err(crate::host::SettingsFailure {
            message: "save rejected".into(),
            snapshot: None,
        }))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert!(view.settings_editor.initialized);
        assert!(view.settings_editor.controls.is_some());
        assert_eq!(
            view.settings_editor.model.error.as_deref(),
            Some("save rejected")
        );
        assert_ne!(
            view.settings_editor.draft.launch_at_login,
            view.preferences.launch_at_login
        );
    });

    // Close auxiliary windows via go_back and reopen them without reading settings snapshots.
    update_window(cx, shelf_win, |window, cx| {
        shelf_view.update(cx, |view, cx| view.go_back(window, cx));
    });
    update_window(cx, tasks_win, |window, cx| {
        tasks_view.update(cx, |view, cx| view.go_back(window, cx));
    });
    let reads_before_reopen = live.settings_diagnostics().snapshot_reads;
    let (_reopened_shelf_win, reopened_shelf) = open_shelf(cx, live.clone());
    let (_reopened_tasks_win, reopened_tasks) = open_tasks(cx, live.clone());
    assert_eq!(
        live.settings_diagnostics().snapshot_reads,
        reads_before_reopen
    );
    cx.update(|cx| {
        assert!(reopened_shelf.read(cx).settings_editor.controls.is_none());
        assert!(reopened_tasks.read(cx).settings_editor.controls.is_none());
    });
}

#[gpui_kit::test]
fn pending_query_cancels_stale_timers_and_keeps_windows_isolated(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let (_dir, live) = open_test_live_runtime();
    let main_live = live.clone();
    let (main_win, main_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::live(window, cx, main_live, Locale::En))
    });

    // 1. Browser Workbench: 100 rapid inputs (A -> B -> A) dispatch only 1 query.
    let browser_session = live.open_browser_session().unwrap();
    update_window(cx, main_win, |_, cx| {
        main_view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.screen = Screen::BrowserWorkbench;
            view.browser.model.session_id = Some(browser_session);
            for i in 0..100 {
                let query = match i % 3 {
                    0 => "alpha",
                    1 => "beta",
                    _ => "alpha",
                };
                view.browser.model.set_query(query.to_owned());
                view.schedule_browser_query(cx);
            }
        });
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(89));
    cx.run_until_parked();
    cx.update(|cx| {
        let stats = main_view.read(cx).browser.pending.stats;
        assert_eq!(stats.created, 100);
        assert_eq!(stats.cancelled, 99);
        assert_eq!(stats.dispatched, 0);
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(2));
    cx.run_until_parked();
    cx.update(|cx| {
        let stats = main_view.read(cx).browser.pending.stats;
        assert_eq!(stats.dispatched, 1);
        assert_eq!(stats.accepted, 1);
    });

    // Late stale browser response after mode/query change is rejected.
    let (stale_tx, stale_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            let stale_rev = view.browser.model.revision;
            view.poll_browser_query(stale_rx, stale_rev, cx);
            view.browser.model.next_query_revision();
        });
    });
    stale_tx
        .send(Ok(crate::host::BrowserWorkbenchViewSnapshot {
            revision: 0,
            browser: crate::host::BrowserKind::Chrome,
            mode: crate::host::BrowserWorkbenchMode::Tabs,
            query: String::new(),
            availability: crate::host::BrowserWorkbenchAvailability::Ready,
            profiles: Vec::new(),
            selected_profile_id: None,
            items: Vec::new(),
            truncated: false,
            warnings: Vec::new(),
        }))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(main_view.read(cx).browser.pending.stats.accepted, 1);
    });

    // 2. Application History: 100 rapid inputs and stale source switch rejection.
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            view.screen = Screen::ApplicationHistory;
            view.app_history.model.session_id = Some(99);
            view.app_history.model.selected_source = Some("source-a".into());
            for i in 0..100 {
                let query = if i % 2 == 0 { "alpha" } else { "beta" };
                view.app_history.model.set_query(query.to_owned());
                view.schedule_app_history_search(cx);
            }
        });
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(121));
    cx.run_until_parked();
    cx.update(|cx| {
        let stats = main_view.read(cx).app_history.pending.stats;
        assert_eq!(stats.created, 100);
        assert_eq!(stats.cancelled, 99);
        assert_eq!(stats.dispatched, 1);
    });
    let (hist_tx, hist_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            let req_id = view.app_history.model.query_generation;
            view.poll_app_history_search(
                hist_rx,
                req_id,
                "source-a".into(),
                view.app_history.model.query.clone(),
                cx,
            );
            view.app_history.model.selected_source = Some("source-b".into());
        });
    });
    hist_tx
        .send(Ok(crate::host::AppHistorySnapshot {
            source_id: "source-a".into(),
            items: Vec::new(),
            failed_sources: Vec::new(),
            notice: None,
        }))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(main_view.read(cx).app_history.pending.stats.accepted, 0);
    });

    // 3. Clipboard: 100 rapid inputs, hide-cancels-main, and independent ClipboardShelf window.
    let (_shelf_win, shelf_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| {
            let mut view = LauncherView::build(
                window,
                cx,
                LauncherModel::loading(Locale::En),
                Locale::En,
                None,
                None,
                ViewKind::ClipboardShelf,
            );
            view.screen = Screen::ClipboardShelf;
            view
        })
    });
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            view.live = None;
            view.screen = Screen::Clipboard;
            for i in 0..100 {
                let query = if i % 2 == 0 { "clip-a" } else { "clip-b" };
                view.clipboard.model.query = query.to_owned();
                view.schedule_clipboard_search(cx);
            }
        });
        shelf_view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.clipboard.model.query = "shelf-query".to_owned();
            view.schedule_clipboard_search(cx);
        });
        // Hiding Main cancels Main's pending timers but must NOT cancel Shelf's active timer.
        main_view.update(cx, |view, cx| {
            view.prepare_hide(cx);
        });
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(81));
    cx.run_until_parked();
    cx.update(|cx| {
        let main_stats = main_view.read(cx).clipboard.pending.stats;
        assert_eq!(main_stats.created, 100);
        assert_eq!(main_stats.cancelled, 100);
        assert_eq!(main_stats.fired, 0);
        assert_eq!(main_stats.dispatched, 0);

        let shelf_stats = shelf_view.read(cx).clipboard.pending.stats;
        assert_eq!(shelf_stats.created, 1);
        assert_eq!(shelf_stats.cancelled, 0);
        assert_eq!(shelf_stats.fired, 1);
    });

    // Returning to Clipboard on Main and typing again fires and dispatches cleanly.
    let (clip_tx, clip_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.screen = Screen::Clipboard;
            view.clipboard.model.query = "after-return".to_owned();
            view.schedule_clipboard_search(cx);
        });
    });
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(81));
    cx.run_until_parked();
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            view.begin_clipboard_read(clip_rx, cx);
        });
    });
    clip_tx
        .send(Ok(crate::host::ClipboardSnapshot {
            recording: true,
            recording_enabled: true,
            available: true,
            paused_until_ms: None,
            retention_days: 30,
            storage_usage: None,
            notice: None,
            items: Vec::new(),
        }))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let main_stats = main_view.read(cx).clipboard.pending.stats;
        assert_eq!(main_stats.created, 101);
        assert_eq!(main_stats.fired, 1);
        assert_eq!(main_stats.dispatched, 1);
        assert_eq!(main_stats.accepted, 1);
    });
}

#[gpui_kit::test]
fn shortcut_catalog_ignores_stale_results_across_settings_reopen(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    let (_dir, live) = open_test_live_runtime();
    let main_live = live.clone();
    let (main_win, main_view) = open_hidden_window(cx, move |window, cx| {
        cx.new(|cx| LauncherView::live(window, cx, main_live, Locale::En))
    });

    let action = |id: &str| crate::host::ShortcutCatalogAction {
        action_id: id.into(),
        title: id.into(),
        localized_titles: std::collections::BTreeMap::new(),
        context_types: Vec::new(),
    };

    // 1. Open Settings -> issue request -> close Settings (unloads controls) -> late response ignored.
    let (tx1, rx1) = tokio::sync::oneshot::channel();
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            view.live = None;
            assert!(view.open_settings(window, cx));
            view.poll_shortcut_catalog_request(rx1, cx);
            assert!(view.shortcuts.catalog_loading);
            view.toggle_screen(window, cx);
            assert_eq!(view.screen, Screen::Launcher);
            assert!(!view.shortcuts.catalog_loading);
        });
    });
    tx1.send(Ok(vec![action("stale.closed")])).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert!(view.shortcuts.catalog.is_empty());
        assert!(!view.shortcuts.catalog_loading);
    });

    // 2. Open Settings (#1b) -> close & reopen (#2) in the same session -> #2 wins even if #1b fails later.
    let (tx_old, rx_old) = tokio::sync::oneshot::channel();
    let (tx_new, rx_new) = tokio::sync::oneshot::channel();
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            assert!(view.open_settings(window, cx));
            view.poll_shortcut_catalog_request(rx_old, cx);
            view.toggle_screen(window, cx);
            assert!(view.open_settings(window, cx));
            view.poll_shortcut_catalog_request(rx_new, cx);
        });
    });
    tx_new.send(Ok(vec![action("fresh.current")])).unwrap();
    cx.run_until_parked();
    tx_old.send(Err("stale failure".into())).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = main_view.read(cx);
        assert_eq!(view.screen, Screen::Settings);
        assert_eq!(view.shortcuts.catalog.len(), 1);
        assert_eq!(view.shortcuts.catalog[0].action_id, "fresh.current");
        assert!(view.notice.is_none());
    });
}

#[gpui_kit::test]
fn quick_add_uncommitted_input_marks_settings_dirty_folds_on_save_and_clears_on_discard(
    cx: &mut TestAppContext,
) {
    let (main_win, main_view) = open_view(cx);
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            assert!(view.open_settings(window, cx));
            let exclusion_input = view.settings_editor.controls().quick_add_inputs[1].clone();
            let app_input = view.settings_editor.controls().quick_add_inputs[2].clone();
            set_input_value(&exclusion_input, "custom_ignored_dir", window, cx);
            set_input_value(&app_input, "com.example.QuickApp", window, cx);
            assert!(view.settings_has_pending_quick_add(cx));
            assert!(view.settings_dirty(cx));
            assert!(view.settings_category_dirty(
                crate::settings::SettingsCategory::Search,
                &view.settings_editor.draft,
                cx,
            ));
            // Attempting to close must prompt instead of discarding uncommitted quick-add text.
            assert!(!view.request_settings_exit(SettingsExitIntent::Close, window, cx));
            assert!(view.settings_editor.close_pending);
            assert!(view.settings_editor.controls.is_some());
            view.cancel_settings_close_prompt(window, cx);

            // Saving folds quick-add values into preferences & textareas and clears quick-add fields.
            view.save_settings(cx);
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        main_view.update(cx, |view, cx| {
            assert!(view
                .preferences
                .file_search_excluded_names
                .contains(&"custom_ignored_dir".to_owned()));
            assert!(view
                .preferences
                .excluded_apps
                .contains(&"com.example.QuickApp".to_owned()));
            assert!(!view.settings_has_pending_quick_add(cx));
            assert!(!view.settings_dirty(cx));
            assert!(view
                .settings_editor
                .controls()
                .file_exclusions_input
                .read(cx)
                .value()
                .contains("custom_ignored_dir"));
            assert!(view
                .settings_editor
                .controls()
                .excluded_apps_input
                .read(cx)
                .value()
                .contains("com.example.QuickApp"));
        });
    });

    // Typing new uncommitted quick-add text and discarding clears it and allows unloading on close.
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            let roots_input = view.settings_editor.controls().quick_add_inputs[0].clone();
            set_input_value(&roots_input, "/tmp/discarded-root", window, cx);
            assert!(view.settings_dirty(cx));
            view.discard_settings(window, cx);
            assert_eq!(view.screen, Screen::Launcher);
            assert!(view.settings_editor.controls.is_none());
            assert!(!view
                .preferences
                .file_search_roots
                .contains(&"/tmp/discarded-root".to_owned()));
        });
    });
}
