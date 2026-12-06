use super::*;
#[cfg(target_os = "macos")]
use anywhere_protocol::{HostView, InputMode};

#[gpui_kit::test]
fn standalone_windows_construct_only_their_own_tool_editors(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    for kind in [
        ViewKind::ClipboardShelf,
        ViewKind::Tasks,
        ViewKind::ToolWindow,
    ] {
        let (_, view) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        show: false,
                        focus: false,
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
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
                    },
                )
            })
            .unwrap();
        cx.update(|cx| {
            let view = view.read(cx);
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
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[cfg(target_os = "macos")]
fn write_test_awplugin(path: &std::path::Path, id: &str, name: &str, command_title: &str) {
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "id": id,
        "name": name,
        "version": "1.0.0",
        "apiVersion": "2",
        "platforms": ["macos"],
        "entry": "index.html",
        "permissions": [],
        "commands": [{
            "id": "open",
            "title": command_title,
            "keywords": ["third", "party", "custom"],
            "accepts": [],
            "entrypoint": "workspace"
        }]
    });
    let entries: [(&str, Vec<u8>); 2] = [
        ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ("index.html", b"<!doctype html><p>third-party</p>".to_vec()),
    ];
    let mut archive = Vec::new();
    let mut central = Vec::new();
    for (entry_name, data) in &entries {
        let name_bytes = entry_name.as_bytes();
        let sum = crc32(data);
        let len = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name_bytes.len()).unwrap();
        let offset = u32::try_from(archive.len()).unwrap();

        archive.extend_from_slice(b"PK\x03\x04");
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&sum.to_le_bytes());
        archive.extend_from_slice(&len.to_le_bytes());
        archive.extend_from_slice(&len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(data);

        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&sum.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = u32::try_from(archive.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    archive.extend_from_slice(&central);
    archive.extend_from_slice(b"PK\x05\x06");
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, archive).unwrap();
}

#[cfg(target_os = "macos")]
fn open_live_web_tool(
    live: &LiveLauncher,
    query: &str,
    command_id: &str,
) -> (
    anywhere_protocol::SessionId,
    String,
    crate::host::WebDocument,
) {
    let id = live.reserve_activation().unwrap();
    let initial = live
        .activate_session(id, InputMode::Search)
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let searched = live
        .update_input(
            query.to_owned(),
            initial.revision + 1,
            None,
            InputMode::Search,
        )
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let candidate = searched
        .candidates
        .iter()
        .find(|candidate| candidate.command_id.as_deref() == Some(command_id))
        .unwrap_or_else(|| panic!("missing command candidate {command_id}"));
    let result = live
        .execute(searched.revision, candidate.id.clone())
        .blocking_recv()
        .unwrap()
        .unwrap();
    let Some(HostView::WebPlugin { invocation_id }) = result.view else {
        panic!("expected HostView::WebPlugin");
    };
    let document = live
        .open_web_document(invocation_id.clone(), None)
        .blocking_recv()
        .unwrap()
        .unwrap();
    (id, invocation_id, document)
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn builtin_json_workspace_stages_automatically_and_hides_removal_actions(cx: &mut TestAppContext) {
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
    let json_pkg = packages
        .iter()
        .find(|package| package.id == "dev.anywhere.json-workspace")
        .expect("built-in JSON Workspace should load without manual import");
    assert!(json_pkg.builtin);
    assert!(json_pkg.enabled);
    assert!(json_pkg.available);
    assert!(!json_pkg.rollback);

    let (window, view) = open_view(cx);
    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::WebPackages;
            view.presence.presented = true;
            view.web.apply(packages);
            view.web.selected = 0;
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport_to_desired(cx, window, &view);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("web-package-0").is_some());
        assert!(window
            .try_find("web-toggle-dev.anywhere.json-workspace")
            .is_some());
        assert!(window.try_find("web-package-more").is_none());
    })
    .unwrap();
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn standalone_tool_window_is_unavailable_for_non_web_screens_and_available_for_builtin_json_workspace(
    cx: &mut TestAppContext,
) {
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
    let (session_id, invocation_id, builtin_doc) = open_live_web_tool(
        &live,
        "JSON Workspace",
        "web:dev.anywhere.json-workspace:open",
    );
    assert!(builtin_doc.builtin);

    let (window, view) = open_view(cx);
    for non_web_screen in [
        Screen::FileSearch,
        Screen::Clipboard,
        Screen::ApplicationHistory,
    ] {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.live = Some(live.clone());
                view.presence.presented = true;
                view.live_state.session_id = Some(session_id);
                view.screen = non_web_screen;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(!view.read(cx).can_open_tool_window());
            assert!(window.try_find("page-open-window").is_none());
        })
        .unwrap();
    }

    cx.update_window(window, |_, _window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::WebTool;
            view.web_surface.invocation_id = Some(invocation_id.clone());
            view.web_surface.document = Some(builtin_doc.clone());
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport_to_desired(cx, window, &view);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(view.read(cx).can_open_tool_window());
        assert!(window.try_find("page-open-window").is_none());
        window.click("web-tool-actions", cx);
        window.render_frame(cx);
        assert!(window.try_find("web-tool-action-0").is_some());
        assert!(window.try_find("web-tool-action-1").is_none());
        assert!(window.try_find("page-open-window").is_some());
        window.click("page-open-window", cx);
    })
    .unwrap();
    let (child_handle, child) = cx.update(|cx| {
        let parent_view = view.read(cx);
        assert_eq!(parent_view.screen, Screen::Launcher);
        let (child_handle, child) = parent_view.tool_window_handles().next().unwrap();
        (child_handle, child.upgrade().unwrap())
    });
    cx.run_until_parked();
    cx.update_window(child_handle, |_, window, cx| {
        let child_view = child.read(cx);
        assert_eq!(child_view.screen, Screen::WebTool);
        assert!(child_view.kind == ViewKind::ToolWindow);
        assert!(child_view
            .web_surface
            .document
            .as_ref()
            .is_some_and(|doc| doc.builtin && doc.handle != builtin_doc.handle));
        assert!(child_view
            .live
            .as_ref()
            .unwrap()
            .web_runtime()
            .application()
            .is_session_active(session_id));
        window.render_frame(cx);
        assert!(window.try_find("tool-window-titlebar").is_some());
        assert!(window.try_find("page-back").is_none());
        assert!(window.try_find("page-escape").is_none());
        assert!(window.try_find("web-tool-actions").is_none());
        assert!(window.try_find("web-tool-reload").is_some());
        child.update(cx, |view, cx| {
            assert!(view.handle_web_view_escape_from_platform(window, cx));
        });
    })
    .unwrap();
    cx.update(|cx| {
        assert!(!cx.windows().contains(&child_handle));
        assert!(!child
            .read(cx)
            .live
            .as_ref()
            .unwrap()
            .web_runtime()
            .application()
            .is_session_active(session_id));
    });
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn tool_window_and_reopened_launcher_keep_independent_query_and_lifetime(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let package_path = directory.path().join("third-party.awplugin");
    write_test_awplugin(
        &package_path,
        "dev.example.third-party-tool",
        "Third Party Tool",
        "Open Third Party Tool",
    );
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let review = live
        .inspect_web_package(
            package_path.clone(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!review.updating);
    live.approve_web_package(review.token)
        .blocking_recv()
        .unwrap()
        .unwrap();

    let (id, invocation_id, document) = open_live_web_tool(
        &live,
        "Third Party Tool",
        "web:dev.example.third-party-tool:open",
    );
    assert!(!document.builtin);

    let (main, parent) = open_view(cx);
    cx.update_window(main, |_, _, cx| {
        parent.update(cx, |view, cx| {
            view.live = Some(live.clone());
            view.presence.presented = true;
            view.live_state.session_id = Some(id);
            view.screen = Screen::WebTool;
            view.web_surface.invocation_id = Some(invocation_id);
            view.web_surface.document = Some(document.clone());
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport_to_desired(cx, main, &parent);
    cx.update_window(main, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("page-open-window").is_none());
        window.click("web-tool-actions", cx);
        window.render_frame(cx);
        assert!(window.try_find("web-tool-action-0").is_some());
        assert!(window.try_find("web-tool-action-1").is_none());
        assert!(window.try_find("page-open-window").is_some());
        window.click("page-open-window", cx);
    })
    .unwrap();
    let (handle, child) = cx.update(|cx| {
        let view = parent.read(cx);
        assert_eq!(view.screen, Screen::Launcher);
        let (handle, child) = view.tool_window_handles().next().unwrap();
        (handle, child.upgrade().unwrap())
    });
    cx.run_until_parked();
    let new_session = live.reserve_activation().unwrap();
    cx.update_window(main, |_, window, cx| {
        parent.update(cx, |view, cx| {
            view.live_state.session_id = Some(new_session);
            set_input_value(view.search_input(), "separate", window, cx);
        });
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        let view = child.read(cx);
        assert_eq!(view.screen, Screen::WebTool);
        assert!(view.kind == ViewKind::ToolWindow);
        assert!(!view.dismiss_on_focus_loss());
        assert_ne!(
            view.web_surface
                .document
                .as_ref()
                .map(|doc| doc.handle.as_str()),
            Some(document.handle.as_str())
        );
        assert!(view
            .live
            .as_ref()
            .unwrap()
            .web_runtime()
            .application()
            .is_session_active(id));
        window.render_frame(cx);
        assert!(window.try_find("tool-window-titlebar").is_some());
        assert!(window.try_find("page-back").is_none());
        assert!(window.try_find("page-escape").is_none());
        assert!(window.try_find("web-tool-actions").is_none());
        assert!(window.try_find("web-tool-reload").is_some());
        child.update(cx, |view, cx| {
            assert!(view.handle_web_view_escape_from_platform(window, cx));
        });
    })
    .unwrap();
    cx.update(|cx| {
        assert!(!cx.windows().contains(&handle));
        assert_eq!(parent.read(cx).search_input().read(cx).value(), "separate");
        assert!(live
            .web_runtime()
            .application()
            .is_session_active(new_session));
        assert!(!child
            .read(cx)
            .live
            .as_ref()
            .unwrap()
            .web_runtime()
            .application()
            .is_session_active(id));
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
fn live_web_packages_load_builtin_json_workspace_on_windows() {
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
                    .any(|pkg| pkg.id == "dev.anywhere.json-workspace" && pkg.enabled),
                "expected built-in JSON Workspace to be enabled on Windows: {packages:?}"
            );
        }
        other => panic!("expected Web packages on Windows, got {other:?}"),
    }
}

#[gpui_kit::test]
fn revoked_tool_window_exposes_reopen_state(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.kind = ViewKind::ToolWindow;
            view.live_state.session_id = None;
            view.screen = Screen::UnsupportedTool;
            view.presence.presented = true;
            cx.notify();
        });
    })
    .unwrap();
    sync_test_viewport_to_desired(cx, window, &view);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("expired-tool-window").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn returning_after_opening_a_web_tool_window_restores_the_launcher_entry(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.screen = Screen::WebTool;
            view.go_back(window, cx);
            assert_eq!(view.screen, Screen::Launcher);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn closing_tasks_with_an_inflight_reply_leaves_the_main_settings_draft_intact(
    cx: &mut TestAppContext,
) {
    use crate::host::{ExecutionDetail, ExecutionRow};
    use anywhere_protocol::ExecutionSessionStatus;

    let (main, launcher) = open_view(cx);
    cx.update_window(main, |_, window, cx| {
        launcher.update(cx, |view, cx| {
            assert!(view.open_settings(window, cx));
            view.settings_editor.draft.launch_at_login = !view.preferences.launch_at_login;
        });
        window.render_frame(cx);
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings-close-prompt").is_some());
    })
    .unwrap();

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
    let (tasks, tool) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                cx,
                |window, cx| {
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
                        view.tasks.model.apply_rows(vec![task.clone()]);
                        let request = view.tasks.model.begin_detail_request().unwrap();
                        view.poll_task_detail(receiver, request, task.id.clone(), cx);
                        view
                    });
                    cx.new(|cx| {
                        crate::launcher::ToolWindowView::new(tool, launcher.downgrade(), window, cx)
                    })
                },
            )
        })
        .unwrap();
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

    cx.update_window(main, |_, window, cx| {
        window.render_frame(cx);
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
    })
    .unwrap();
}
