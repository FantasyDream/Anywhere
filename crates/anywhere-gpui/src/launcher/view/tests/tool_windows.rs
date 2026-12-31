use super::*;

#[gpui_kit::test]
fn standalone_windows_construct_only_their_own_tool_editors(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for kind in [
        ViewKind::ClipboardShelf,
        ViewKind::Tasks,
        ViewKind::ToolWindow,
    ] {
        let (_, view) = open_hidden_window(cx, move |window, cx| {
            cx.new(|cx| {
                LauncherView::build(
                    window,
                    cx,
                    LauncherModel::preview(Locale::En),
                    Locale::En,
                    None,
                    None,
                    kind,
                )
            })
        });
        read_view(cx, &view, |view, _| {
            assert!(view.input.is_none());
            assert!(view.content_input.is_none());
            assert!(view.settings_editor.controls.is_none());
            assert!(view.shortcuts.controls.is_none());
            assert_eq!(view.clipboard.has_input(), kind == ViewKind::ClipboardShelf);
            assert_eq!(view.tasks.has_input(), kind == ViewKind::Tasks);
            assert!(!view.browser.has_input());
            assert!(!view.app_history.has_input());
            assert!(!view.web_list.has_input());
        });
    }
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn builtin_json_workspace_is_staged_as_native_not_as_a_web_package(cx: &mut TestAppContext) {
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
    let packages = live.web_packages().blocking_recv().unwrap().unwrap();
    assert!(packages
        .iter()
        .all(|package| package.id != "dev.anywhere.json-workspace"));
    let native = live.web_runtime().native_package_statuses().unwrap();
    let json_pkg = native
        .iter()
        .find(|package| package.id == "dev.anywhere.json-workspace")
        .expect("built-in JSON Workspace should be staged as a native package");
    assert!(json_pkg.builtin);
    assert!(json_pkg.enabled);
    assert!(json_pkg.available);
    assert!(!json_pkg.rollback);

    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.screen = Screen::WebPackages;
        view.presence.presented = true;
        view.web.apply(packages);
        view.web.selected = 0;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("web-package-0").is_none());
        assert!(window
            .try_find("web-toggle-dev.anywhere.json-workspace")
            .is_none());
    });
}

#[cfg(not(any(target_os = "macos", windows)))]
#[test]
fn live_web_packages_report_unsupported_host() {
    let directory = tempfile::tempdir().unwrap();
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            directory.path().join("data"),
            directory.path().join("plugins"),
        ),
    )
    .unwrap();
    assert!(matches!(
        live.web_packages().blocking_recv().unwrap(),
        Err(message) if message.contains("Web tools are not enabled on this platform")
    ));
}

#[cfg(windows)]
#[test]
fn live_web_packages_do_not_stage_native_json_workspace_on_windows() {
    let directory = tempfile::tempdir().unwrap();
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            directory.path().join("data"),
            directory.path().join("plugins"),
        ),
    )
    .unwrap();
    match live.web_packages().blocking_recv().unwrap() {
        Ok(packages) => {
            assert!(
                packages
                    .iter()
                    .all(|pkg| pkg.id != "dev.anywhere.json-workspace"),
                "native JSON Workspace must not remain a built-in Web package on Windows: {packages:?}"
            );
        }
        other => panic!("expected Web packages on Windows, got {other:?}"),
    }
}

#[gpui_kit::test]
fn revoked_tool_window_exposes_reopen_state(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.kind = ViewKind::ToolWindow;
        view.live_state.session_id = None;
        view.screen = Screen::UnsupportedTool;
        view.presence.presented = true;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("expired-tool-window").is_some());
    });
}

#[gpui_kit::test]
fn closing_tasks_with_an_inflight_reply_leaves_the_main_settings_draft_intact(
    cx: &mut TestAppContext,
) {
    use crate::host::{ExecutionDetail, ExecutionRow};
    use anywhere_protocol::ExecutionSessionStatus;

    let (main, launcher) = open_view(cx);
    update_window(cx, main, |window, cx| {
        launcher.update(cx, |view, cx| {
            assert!(view.open_settings(window, cx));
            view.settings_editor.draft.launch_at_login = !view.preferences.launch_at_login;
        });
        window.render_frame(cx);
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings-close-prompt").is_some());
    });

    let task = ExecutionRow {
        id: "task".into(),
        title: "Task".into(),
        directory: String::new(),
        command: "fixture".into(),
        status: ExecutionSessionStatus::Running,
        output_revision: 1,
        exit_code: None,
        started_at_ms: 0,
        finished_at_ms: None,
        output_truncated: false,
        error: None,
    };
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_launcher = launcher.downgrade();
    let window_task = task.clone();
    let (tasks, tool) = open_hidden_window(cx, move |window, cx| {
        let tool = cx.new(|cx| {
            let mut view = LauncherView::build(
                window,
                cx,
                LauncherModel::preview(Locale::En),
                Locale::En,
                None,
                None,
                ViewKind::Tasks,
            );
            view.screen = Screen::Tasks;
            view.presence.presented = true;
            view.tasks.model.apply_rows(vec![window_task.clone()]);
            let request = view.tasks.model.begin_detail_request().unwrap();
            view.poll_task_detail(receiver, request, window_task.id.clone(), cx);
            view
        });
        cx.new(|cx| crate::launcher::ToolWindowView::new(tool, main_launcher, window, cx))
    });
    let tool = cx.update(|cx| tool.read(cx).launcher.clone());
    cx.run_until_parked();

    assert!(!VisualTestContext::from_window(tasks, cx).simulate_close());
    assert!(sender
        .send(Ok(ExecutionDetail {
            row: task,
            stdout: "arrived after close".into(),
            stderr: "".into(),
        }))
        .is_ok());
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(!cx.windows().contains(&tasks));
        assert!(cx.windows().contains(&main));
        let tool = tool.read(cx);
        assert!(!tool.presence.presented);
        assert!(tool.tasks.model.detail.is_none());
    });

    render_and_update(cx, main, |window, cx| {
        assert!(window.try_find("settings-close-prompt").is_some());
        window.click("keep-editing", cx);
        launcher.update(cx, |view, cx| {
            assert_eq!(view.screen, Screen::Settings);
            assert!(view.settings_dirty(cx));
            assert_ne!(
                view.settings_editor.draft.launch_at_login,
                view.preferences.launch_at_login
            );
        });
    });
}

#[gpui_kit::test]
fn stale_tool_window_callbacks_do_not_exit_or_corrupt_switched_pages(cx: &mut TestAppContext) {
    use crate::launcher::view::tool_window::{OpenToolWindow, ToolWindowOpenOrigin};

    let (main_win, main_view) = open_view(cx);
    let (other_win, other_view) = open_view(cx);

    let origin_1 = cx
        .update_window(main_win, |_, _, cx| {
            main_view.update(cx, |view, _| {
                view.presence.presented = true;
                view.screen = Screen::TextPad;
                view.live_state.generation = 1;
                view.live_state.session_id = Some(10);
                view.tool_windows.opening = Some("doc-1".into());
                ToolWindowOpenOrigin::TextPad {
                    key: "doc-1".into(),
                    generation: 1,
                    session_id: Some(10),
                }
            })
        })
        .unwrap();

    // Switching pages before open completes must register the window without exiting the new screen.
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.finish_open_tool_window_ok(
                &origin_1,
                Some(OpenToolWindow {
                    key: "doc-1".into(),
                    handle: other_win,
                    view: other_view.downgrade(),
                }),
                window,
                cx,
            );
            assert!(view.tool_windows.opening.is_none());
            assert_eq!(view.tool_windows.open.len(), 1);
            assert_eq!(view.screen, Screen::Clipboard);
        });
    });

    // Advancing the generation must keep newer `opening` intact and ignore stale Err callbacks.
    let origin_2 = cx
        .update_window(main_win, |_, _, cx| {
            main_view.update(cx, |view, cx| {
                view.screen = Screen::TextPad;
                view.live_state.generation = 2;
                view.tool_windows.opening = Some("doc-2".into());
                view.finish_open_tool_window_err(&origin_1, "stale failure".into(), cx);
                assert_eq!(view.tool_windows.opening.as_deref(), Some("doc-2"));
                assert!(view.notice.is_none());
                assert_eq!(view.screen, Screen::TextPad);
                ToolWindowOpenOrigin::TextPad {
                    key: "doc-2".into(),
                    generation: 2,
                    session_id: Some(10),
                }
            })
        })
        .unwrap();

    // Current-origin failure shows notice and clears opening; current-origin success keeps TextPad open.
    update_window(cx, main_win, |window, cx| {
        main_view.update(cx, |view, cx| {
            view.finish_open_tool_window_err(&origin_2, "current failure".into(), cx);
            assert!(view.tool_windows.opening.is_none());
            assert_eq!(view.notice.as_deref(), Some("current failure"));
            view.clear_notice();
            view.tool_windows.opening = Some("doc-2".into());
            view.finish_open_tool_window_ok(&origin_2, None, window, cx);
            assert!(view.tool_windows.opening.is_none());
            assert_eq!(view.screen, Screen::TextPad);
        });
    });
}
