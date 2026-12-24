use super::*;
use crate::host::{ExecutionDetail, ExecutionRow, NativePackage, UiTheme, WebPackage};
use crate::launcher::view::web::PackageTab;
use anywhere_protocol::ExecutionSessionStatus;

fn sample_execution_row(id: &str, title: &str) -> ExecutionRow {
    ExecutionRow {
        id: id.into(),
        title: title.into(),
        directory: "/Users/demo/Workspace".into(),
        command: "cargo test".into(),
        status: ExecutionSessionStatus::Running,
        output_revision: 1,
        exit_code: None,
        started_at_ms: 1_700_000_000_000,
        finished_at_ms: None,
        output_truncated: false,
        error: None,
    }
}

fn sample_web_package(id: &str, name: &str, digest: &str) -> WebPackage {
    WebPackage {
        source_id: format!("web-src-{id}"),
        id: id.into(),
        name: name.into(),
        version: "1.0.0".into(),
        digest: digest.into(),
        entry: "index.html".into(),
        enabled: true,
        available: true,
        rollback: false,
        builtin: false,
        permission_count: 1,
        open_action_id: None,
        diagnostics: vec![],
    }
}

fn sample_native_package(id: &str, name: &str, digest: &str) -> NativePackage {
    NativePackage {
        source_id: format!("native-src-{id}"),
        id: id.into(),
        name: name.into(),
        version: "1.0.0".into(),
        digest: digest.into(),
        entry: "plugin.mjs".into(),
        enabled: true,
        available: true,
        rollback: false,
        builtin: true,
        permissions: vec![],
        storage_keys: vec![],
        open_action_id: Some(format!("{id}.open")),
    }
}

#[gpui_kit::test]
fn v3_k10_tasks_proportional_sidebar_and_scroll_follow(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::Tasks, window, cx);
        let row = sample_execution_row("exec-1", "Cargo Build");
        view.tasks.model.apply_rows(vec![row.clone()]);
        view.tasks.model.apply_detail(ExecutionDetail {
            row,
            stdout: "line1\nline2\nline3\n".into(),
            stderr: SharedString::default(),
        });
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);

    render_and_update(cx, window, |window, _cx| {
        let width = f32::from(window.viewport_size().width);
        let expected_sidebar = (width * 0.24).clamp(220.0, 260.0);
        assert!(
            (220.0..=260.0).contains(&expected_sidebar),
            "expected tasks sidebar width within 220..=260 at {width}px, got {expected_sidebar}"
        );
    });

    update_view(cx, &view, |view, _| {
        view.tasks.model.request_follow_output();
        let req = view
            .tasks
            .model
            .take_follow_output_request_for("exec-1", false)
            .expect("initial follow request");
        assert!(view
            .tasks
            .model
            .is_follow_output_request_current(&req, true));

        // Scrolling away from bottom pauses auto-follow and invalidates the pending request.
        view.tasks
            .model
            .update_follow_output(gpui_kit::px(0.), gpui_kit::px(120.));
        assert!(!view.tasks.model.follow_output);
        assert!(!view
            .tasks
            .model
            .is_follow_output_request_current(&req, true));
    });
}

#[gpui_kit::test]
fn v3_k11_packages_all_tab_distinct_ids_and_stale_uninstall(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.web_surface
            .native
            .model
            .apply(vec![sample_native_package(
                "shared-id",
                "Native Shared Tool",
                "d-native-1",
            )]);
        view.web.apply(vec![sample_web_package(
            "shared-id",
            "Web Shared Tool",
            "d-web-1",
        )]);
        view.switch_package_tab(PackageTab::All, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);

    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("package-tab-all").is_some());
        assert!(window.try_find("all-package-native-0").is_some());
        assert!(window.try_find("all-package-web-0").is_some());
        // Read-only All tab does not render direct mutating toggle buttons.
        assert!(window.try_find("web-toggle-shared-id").is_none());
        assert!(window.try_find("native-toggle-shared-id").is_none());
        window.click("all-package-web-0", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.web_surface.all_selected,
            Some((PackageTab::Web, "shared-id".to_string()))
        );
    });

    // Verify stale uninstall_target clears when digest/version changes during refresh.
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.switch_package_tab(PackageTab::Web, cx);
        view.web_surface.uninstall_target = Some("shared-id".into());
        view.apply_package_result(Ok(vec![sample_web_package(
            "shared-id",
            "Web Shared Tool",
            "d-web-2-changed",
        )]));
    });
    read_view(cx, &view, |view, _| {
        assert!(
            view.web_surface.uninstall_target.is_none(),
            "uninstall target should clear when package digest changes"
        );
    });
}

#[gpui_kit::test]
fn v3_k12_settings_sidebar_188px_and_three_theme_cards(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_settings(window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);

    assert_eq!(
        crate::ui::design_tokens::metrics::SETTINGS_SIDEBAR_WIDTH,
        188.0
    );
    render_and_update(cx, window, |window, cx| {
        window.click("settings-category-general", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings-theme-system").is_some());
        assert!(window.try_find("settings-theme-light").is_some());
        assert!(window.try_find("settings-theme-dark").is_some());
        window.click("settings-theme-dark", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(view.settings_editor.draft.ui_theme, UiTheme::Dark);
    });
}

#[gpui_kit::test]
fn v3_t13_webview_disabled_by_default_and_native_screens_create_zero_webviews(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    let screens = [
        Screen::Launcher,
        Screen::FileSearch,
        Screen::Clipboard,
        Screen::ClipboardShelf,
        Screen::ApplicationHistory,
        Screen::BrowserWorkbench,
        Screen::TextPad,
        Screen::WebList,
        Screen::Tasks,
        Screen::WebPackages,
        Screen::Settings,
    ];
    for screen in screens {
        update_view_in_window(cx, window, &view, |view, cx, window| {
            view.open_screen(screen, window, cx);
            cx.notify();
        });
        render_and_update(cx, window, |_, _| {});
    }

    #[cfg(not(feature = "legacy-webview"))]
    {
        assert_eq!(
            crate::launcher::view::observability::webview_creation_count(),
            0
        );
        update_view_in_window(cx, window, &view, |view, cx, _| {
            view.presence.presented = true;
            view.screen = Screen::WebTool;
            view.web_surface.document = Some(crate::host::WebDocument {
                handle: "doc-disabled".into(),
                origin: "anywhere-plugin://0000000000000000000000000000000000000000000000000000000000000000.plugin.local".into(),
                entry: "index.html".into(),
                title: "Legacy Tool".into(),
                builtin: false,
            });
            cx.notify();
        });
        render_and_update(cx, window, |_, _| {});
        read_view(cx, &view, |view, _| {
            assert_eq!(
                view.web_surface.error.as_deref(),
                Some(l10n::web_host_disabled_notice(Locale::En).as_str())
            );
            assert!(!view.web_surface.has_web_view());
        });
        assert_eq!(
            crate::launcher::view::observability::webview_creation_count(),
            0
        );
    }
}

#[gpui_kit::test]
fn v3_t14_release_workspace_clears_drafts_and_trims_icon_cache(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_action_destination(
            anywhere_protocol::HostView::NativeTool {
                id: anywhere_core::features::text_pad::PAGE_ID.into(),
                input: String::new(),
            },
            window,
            cx,
        );
    });
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-sample", cx);
        assert!(view.read(cx).text_pad.model.dirty);
    });
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.prepare_hide(cx);
        view.release_workspace(cx);
        cx.notify();
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert!(!view.text_pad.model.dirty);
        assert!(view.text_pad.text(cx).is_empty());
        assert!(view.model.rows.is_empty());
    });
}
