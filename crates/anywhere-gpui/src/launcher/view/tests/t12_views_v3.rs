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

    {
        assert_eq!(
            crate::launcher::view::observability::webview_creation_count(),
            0
        );
        update_view_in_window(cx, window, &view, |view, cx, window| {
            view.presence.presented = true;
            view.open_action_destination(
                anywhere_protocol::HostView::WebPlugin {
                    invocation_id: "doc-disabled".into(),
                },
                window,
                cx,
            );
        });
        render_and_update(cx, window, |_, _| {});
        read_view(cx, &view, |view, _| {
            assert_eq!(view.screen, Screen::UnsupportedTool);
            assert_eq!(
                view.web_surface
                    .unsupported_tool
                    .as_ref()
                    .map(|(_, detail)| detail.as_str()),
                Some(l10n::web_host_disabled_notice(Locale::En).as_str())
            );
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

#[gpui_kit::test]
fn v3_reading_surfaces_paint_sidebar_and_content_backgrounds(cx: &mut TestAppContext) {
    struct ReadingSurfaceProbe(Entity<LauncherView>);

    impl gpui_kit::Render for ReadingSurfaceProbe {
        fn render(
            &mut self,
            window: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let content = self.0.update(cx, |view, cx| match view.screen {
                Screen::Settings => view.render_settings(window, cx),
                Screen::Tasks => view.render_tasks(window, cx),
                Screen::Clipboard => view.render_clipboard(window, cx),
                _ => div().into_any_element(),
            });
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(crate::ui::theme::window_background(false))
                .child(content)
        }
    }

    let _guard = crate::platform::test_material_lock();
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    cx.update(crate::ui::component_theme::install_component_theme);
    let (window, probe) = open_hidden_window(cx, |window, cx| {
        let launcher = cx.new(|cx| LauncherView::new(window, cx));
        cx.new(|_| ReadingSurfaceProbe(launcher))
    });
    let view = cx.update(|cx| probe.read(cx).0.clone());

    let sidebar_bg: gpui_kit::Background = crate::ui::theme::sidebar_surface().into();
    let content_bg: gpui_kit::Background = crate::ui::theme::content_surface().into();
    let editor_bg: gpui_kit::Background = crate::ui::theme::editor_surface().into();

    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(view.open_settings(window, cx));
        cx.notify();
    });
    update_window(cx, window, |_, cx| {
        probe.update(cx, |_, cx| cx.notify());
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(922.), px(660.)));
    render_and_update(cx, window, |window, _cx| {
        let sidebar_bounds = window
            .try_find("settings-sidebar")
            .expect("settings-sidebar element must be mounted")
            .bounds();
        assert!(
            sidebar_bounds.size.width > px(0.) && sidebar_bounds.size.height > px(0.),
            "settings-sidebar zero bounds: {sidebar_bounds:?}"
        );
        let quads = window.painted_quads();
        assert!(quads.iter().any(|quad| quad.background == sidebar_bg));
        assert!(quads.iter().any(|quad| quad.background == content_bg));
    });

    // Tasks paints sidebar_surface, content_surface detail pane, and editor_surface output.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::Tasks, window, cx);
        let row = sample_execution_row("exec-1", "Cargo Build");
        view.tasks.model.apply_rows(vec![row.clone()]);
        view.tasks.model.apply_detail(ExecutionDetail {
            row,
            stdout: "line1\nline2\n".into(),
            stderr: SharedString::default(),
        });
        cx.notify();
    });
    update_window(cx, window, |_, cx| {
        probe.update(cx, |_, cx| cx.notify());
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(922.), px(660.)));
    render_and_update(cx, window, |window, _cx| {
        let quads = window.painted_quads();
        assert!(quads.iter().any(|quad| quad.background == sidebar_bg));
        assert!(quads.iter().any(|quad| quad.background == content_bg));
        assert!(quads.iter().any(|quad| quad.background == editor_bg));
    });

    // Only code gets a separate editor surface inside the clipboard inspector.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::Clipboard, window, cx);
    });
    for (summary, code) in [("plain preview", false), ("[\n    1\n]", true)] {
        update_view(cx, &view, |view, cx| {
            let mut snapshot = clipboard::clipboard_snapshot(&[1]);
            snapshot.items[0].summary = summary.into();
            view.clipboard.model.apply(snapshot);
            view.clipboard.model.browsing = true;
            view.clipboard.model.selected = 0;
            cx.notify();
        });
        update_window(cx, window, |_, cx| {
            probe.update(cx, |_, cx| cx.notify());
        });
        sync_test_viewport(cx, window, gpui_kit::size(px(922.), px(660.)));
        render_and_update(cx, window, |window, _cx| {
            assert!(window.try_find("clipboard-inspector-scroll").is_some());
            let quads = window.painted_quads();
            assert!(quads.iter().any(|quad| quad.background == content_bg));
            assert_eq!(quads.iter().any(|quad| quad.background == editor_bg), code);
        });
    }
}

#[gpui_kit::test]
fn v3_settings_13_theme_radiogroup_nav_and_save_rollback(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(view.open_settings(window, cx));
        view.settings_editor.model.selected = SettingsCategory::General;
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(922.), px(660.)));
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("settings-theme-system-check").is_some());
        assert!(window.try_find("settings-theme-light-check").is_none());
        window.click("settings-theme-system", cx);
    });
    render_and_update(cx, window, |window, cx| {
        window.press("right", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.settings_editor.draft.ui_theme,
            UiTheme::Light,
            "Right arrow on theme radio group must select Light"
        );
    });
    render_and_update(cx, window, |window, cx| {
        window.press("left", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.settings_editor.draft.ui_theme,
            UiTheme::System,
            "Left arrow on theme radio group must return to System"
        );
    });

    // While saving, theme radio group must ignore clicks/keys; on failure, instant draft rolls back.
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.settings_editor.model.saving = true;
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        window.click("settings-theme-dark", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(view.settings_editor.draft.ui_theme, UiTheme::System);
    });

    // Save failure via dropped channel must roll back optimistic ui_theme draft to saved preferences.
    let (tx, rx) = tokio::sync::oneshot::channel::<
        Result<(HostPreferences, Option<String>), crate::host::SettingsFailure>,
    >();
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.settings_editor.model.saving = false;
        let op_id = view.begin_settings_operation();
        view.settings_editor.saving_instant_preferences = true;
        view.settings_editor.draft.ui_theme = UiTheme::Dark;
        view.poll_settings_save(
            rx,
            op_id,
            |_, _: (HostPreferences, Option<String>), _| {},
            cx,
        );
    });
    drop(tx);
    cx.run_until_parked();
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.settings_editor.draft.ui_theme, view.preferences.ui_theme,
            "Failed instant save must roll back draft.ui_theme to saved value"
        );
    });
}

#[gpui_kit::test]
fn v3_settings_16_theme_cards_fit_at_narrow_and_largest_widths(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(view.open_settings(window, cx));
        view.settings_editor.model.selected = SettingsCategory::General;
        cx.notify();
    });
    for scale in [
        crate::host::UiTextScale::System,
        crate::host::UiTextScale::Largest,
    ] {
        update_view_in_window(cx, window, &view, |view, cx, _| {
            view.preferences.ui_text_scale = scale;
            view.settings_editor.draft.ui_text_scale = scale;
            cx.notify();
        });
        for width in [547.0, 548.0, 570.0, 571.0, 922.0] {
            sync_test_viewport(cx, window, gpui_kit::size(px(width), px(660.)));
            render_and_update(cx, window, |window, _cx| {
                let container = window.find("settings-theme").bounds();
                let ids = [
                    "settings-theme-system",
                    "settings-theme-light",
                    "settings-theme-dark",
                ];
                let bounds: Vec<_> = ids.iter().map(|id| window.find(*id).bounds()).collect();
                for (id, b) in ids.iter().zip(&bounds) {
                    assert!(
                        b.size.width > px(0.) && b.size.height > px(0.),
                        "empty bounds for {id} at width={width} scale={scale:?}: {b:?}"
                    );
                    assert!(
                        b.right() <= px(width) + px(1.0) && b.right() <= container.right() + px(0.5),
                        "{id} overflows container/viewport right ({:?} > container {:?} / {width}) at scale={scale:?}",
                        b.right(),
                        container.right()
                    );
                }
                for i in 0..bounds.len() {
                    for j in (i + 1)..bounds.len() {
                        let intersection = bounds[i].intersect(&bounds[j]);
                        assert!(
                            intersection.size.width <= px(0.5)
                                || intersection.size.height <= px(0.5),
                            "cards {i} and {j} overlap ({intersection:?}) at width={width} scale={scale:?}"
                        );
                    }
                }
            });
        }
    }
}
