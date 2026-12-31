use super::{startup::start_runtime_worker, windows::*, *};
use crate::{
    host::LiveLauncher,
    launcher::ToolWindowView,
    platform::product_window_background,
    test_support::{open_window, ready},
    ui::{design_tokens::metrics, theme},
};
use gpui_kit::{px, size, WindowBackgroundAppearance, WindowKind, WindowOptions};
use gpui_kit::{test::TestWindowExt as _, TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[gpui_kit::test]
#[cfg(not(windows))]
fn main_window_starts_hidden_as_a_floating_spotlight_surface(cx: &mut TestAppContext) {
    let _guard = crate::platform::test_material_lock();
    cx.update(gpui_kit::init);
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    assert!(matches!(
        app_activation_policy(),
        gpui_kit::ActivationPolicy::Accessory
    ));
    let options = cx.update(main_window_options);
    assert!(!options.show, "launch must not reveal a foreground window");
    assert!(!options.focus, "launch must not steal keyboard focus");
    assert!(!options.is_resizable);
    assert!(!options.is_minimizable);
    assert!(matches!(options.kind, WindowKind::PopUp));
    assert_eq!(
        options.window_background,
        WindowBackgroundAppearance::Blurred
    );
    let titlebar = options.titlebar.expect("launcher titlebar options");
    assert!(titlebar.appears_transparent);
    assert!(titlebar.traffic_light_position.is_none());
}

#[gpui_kit::test]
fn all_application_windows_share_gpui_blurred_and_opaque_fallback(cx: &mut TestAppContext) {
    let _guard = crate::platform::test_material_lock();
    cx.update(gpui_kit::init);
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    assert_eq!(
        cx.update(main_window_options).window_background,
        WindowBackgroundAppearance::Blurred
    );
    assert_eq!(
        cx.update(shelf_window_options).window_background,
        WindowBackgroundAppearance::Blurred
    );
    assert_eq!(
        cx.update(tasks_window_options).window_background,
        WindowBackgroundAppearance::Blurred
    );
    assert_eq!(
        cx.update(|cx| tool_window_options("Tool".into(), cx))
            .window_background,
        WindowBackgroundAppearance::Blurred
    );

    for (reduce_transparency, increase_contrast, effect_unavailable) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        crate::platform::set_material_environment_for_test(
            crate::platform::WindowAppearance::Dark,
            reduce_transparency,
            increase_contrast,
            effect_unavailable,
        );
        assert_eq!(
            cx.update(main_window_options).window_background,
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            cx.update(shelf_window_options).window_background,
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            cx.update(tasks_window_options).window_background,
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            cx.update(|cx| tool_window_options("Tool".into(), cx))
                .window_background,
            WindowBackgroundAppearance::Opaque
        );
    }

    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    assert_eq!(
        cx.update(main_window_options).window_background,
        WindowBackgroundAppearance::Blurred
    );
}

#[gpui_kit::test]
fn theme_and_page_changes_without_backdrop_mode_change_do_not_reset_window_background(
    cx: &mut TestAppContext,
) {
    let _guard = crate::platform::test_material_lock();
    cx.update(gpui_kit::init);
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    let (window, launcher) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: product_window_background(),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    cx.update_window(window, |_, window, cx| {
        launcher.update(cx, |launcher, cx| {
            let _ = launcher.sync_window_background_appearance(window);
            let initial_updates = launcher.background_update_count();

            // Switching light <-> dark without changing Blurred mode does not re-apply background.
            crate::platform::set_material_environment_for_test(
                crate::platform::WindowAppearance::Dark,
                false,
                false,
                false,
            );
            assert!(!launcher.sync_window_background_appearance(window));
            assert_eq!(launcher.background_update_count(), initial_updates);

            // Opening settings and rendering frames do not re-apply background.
            launcher.open_settings(window, cx);
            assert!(!launcher.sync_window_background_appearance(window));
            assert_eq!(launcher.background_update_count(), initial_updates);

            // Enabling reduce transparency switches once to Opaque, and clearing restores Blurred once.
            crate::platform::set_material_environment_for_test(
                crate::platform::WindowAppearance::Dark,
                true,
                false,
                false,
            );
            assert!(launcher.sync_window_background_appearance(window));
            assert_eq!(launcher.background_update_count(), initial_updates + 1);

            crate::platform::set_material_environment_for_test(
                crate::platform::WindowAppearance::Dark,
                false,
                false,
                false,
            );
            assert!(launcher.sync_window_background_appearance(window));
            assert_eq!(launcher.background_update_count(), initial_updates + 2);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
#[cfg(windows)]
fn windows_launcher_starts_as_frameless_popup_without_taskbar_entry(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let options = cx.update(main_window_options);
    assert!(options.show && options.focus && !options.is_minimizable);
    assert!(matches!(options.kind, WindowKind::PopUp));
    assert_eq!(options.window_background, product_window_background());
    assert!(options
        .titlebar
        .is_some_and(|titlebar| titlebar.appears_transparent));
}

#[test]
fn packaged_app_is_an_accessory_menu_bar_application() {
    let info = include_str!("../../macos/Info.plist");
    assert!(info.contains("<key>LSUIElement</key>"));
    assert!(info.contains("<true/>"));
}

#[test]
fn runtime_startup_worker_does_not_block_the_caller() {
    let (started_sender, started_receiver) = mpsc::sync_channel(1);
    let (release_sender, release_receiver) = mpsc::sync_channel(1);
    let (returned_sender, returned_receiver) = mpsc::sync_channel(1);
    let runner = std::thread::spawn(move || {
        let receiver = start_runtime_worker(move || {
            started_sender.send(()).unwrap();
            release_receiver.recv().unwrap();
            Err(anyhow::anyhow!("synthetic startup failure"))
        });
        returned_sender.send(receiver).unwrap();
    });

    let started_at = Instant::now();
    let receiver = returned_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("startup submission must return before storage work finishes");
    assert!(started_at.elapsed() < Duration::from_secs(1));
    started_receiver
        .recv_timeout(Duration::from_secs(1))
        .expect("startup worker must start");
    drop(receiver);
    release_sender.send(()).unwrap();
    runner.join().unwrap();
}

#[test]
fn component_theme_uses_the_product_typography_and_control_tokens() {
    let mut theme = gpui_kit::component::Theme::default();
    crate::ui::component_theme::configure_component_theme(&mut theme);
    assert_eq!(
        theme.font_family.as_ref(),
        crate::platform::ui_font_family()
    );
    assert_eq!(
        theme.mono_font_family.as_ref(),
        crate::platform::mono_font_family()
    );
    assert_eq!(theme.font_size, px(metrics::BODY_SIZE));
    assert_eq!(theme.colors.background, theme::transparent());
    assert_eq!(theme.tokens.background, theme::transparent().into());
    assert_eq!(theme.colors.muted_foreground, theme::placeholder());
    assert_eq!(theme.tokens.input.color, theme::control_border());
    assert_eq!(theme.tokens.button_primary.color, theme::commit_surface());
    assert_eq!(
        theme.tokens.button_secondary.color,
        theme::control_surface()
    );
    assert_eq!(theme.tokens.list_active.color, theme::result_surface(true));
    assert_eq!(theme.tokens.primary.color, theme::commit_surface());
    assert_eq!(theme.tokens.switch_thumb.color, theme::commit_ink());
}

#[gpui_kit::test]
fn component_theme_customizes_tokens_after_dark_mode_loads(cx: &mut TestAppContext) {
    let _guard = crate::platform::test_material_lock();
    cx.update(gpui_kit::init);
    cx.update(install_component_theme);

    cx.update(|cx| {
        let theme = gpui_kit::component::Theme::global(cx);
        let expected_mode = if theme::surface_is_light() {
            gpui_kit::component::ThemeMode::Light
        } else {
            gpui_kit::component::ThemeMode::Dark
        };
        assert_eq!(theme.mode, expected_mode);
        // GPUI Kit resolves the virtual system family after the theme update.
        let fonts = cx.text_system();
        let requested = crate::platform::ui_font_family();
        let resolved = fonts.resolve_font(&gpui_kit::font(requested));
        assert_eq!(
            fonts.resolve_font(&gpui_kit::font(theme.font_family.clone())),
            resolved
        );
        assert_eq!(theme.colors.background, theme::transparent());
        assert_eq!(theme.tokens.background, theme::transparent().into());
        assert_eq!(theme.colors.muted_foreground, theme::placeholder());
        assert_eq!(theme.tokens.input.color, theme::control_border());
        assert_eq!(theme.tokens.button_primary.color, theme::commit_surface());
        assert_eq!(
            theme.tokens.button_secondary.color,
            theme::control_surface()
        );
        assert_eq!(theme.tokens.list_active.color, theme::result_surface(true));
        assert_eq!(theme.tokens.primary.color, theme::commit_surface());
        assert_eq!(theme.tokens.switch_thumb.color, theme::commit_ink());
    });
}

#[gpui_kit::test]
fn component_root_does_not_paint_over_native_material(cx: &mut TestAppContext) {
    use gpui_kit::Styled as _;
    struct ClearContent;
    impl Render for ClearContent {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::div().size_full()
        }
    }
    cx.update(gpui_kit::init);
    cx.update(install_component_theme);
    let (handle, _) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: WindowBackgroundAppearance::Blurred,
            ..Default::default()
        },
        |_, cx| cx.new(|_| ClearContent),
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .painted_quads()
                .iter()
                .all(|quad| quad.background.is_transparent()),
            "the component Root must not fill the transparent product canvas"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn tasks_use_a_separate_resizable_window(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let options = cx.update(tasks_window_options);
    assert!(options.show);
    assert!(options.focus);
    assert!(options.is_resizable);
    assert!(matches!(options.kind, WindowKind::Normal));
    assert_eq!(
        options.window_min_size,
        Some(size(px(metrics::LAUNCHER_REFLOW_WIDTH), px(420.)))
    );
}

#[gpui_kit::test]
fn tasks_window_open_task_resolves_after_the_window_is_registered(cx: &mut TestAppContext) {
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
    let (_main_window, launcher) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        move |window, cx| {
            cx.new(|cx| LauncherView::tasks_window(window, cx, live, crate::l10n::Locale::En))
        },
    );
    let shell = cx.update(|cx| cx.new(|_| ProductShell::new(launcher, None)));
    let opening = cx.update(|cx| shell.update(cx, |shell, cx| shell.open_tasks_window(None, cx)));
    cx.run_until_parked();
    assert!(ready(opening));
    cx.update(|cx| {
        assert!(shell.read(cx).tasks.is_some());
        assert_eq!(cx.windows().len(), 2);
    });
}

#[gpui_kit::test]
fn tool_window_uses_transparent_frameless_glass_chrome(cx: &mut TestAppContext) {
    let _guard = crate::platform::test_material_lock();
    cx.update(gpui_kit::init);
    let options = cx.update(|cx| tool_window_options("JSON Workspace".into(), cx));
    assert!(options.show);
    assert!(options.focus);
    assert!(options.is_resizable);
    assert!(matches!(options.kind, WindowKind::Normal));
    assert_eq!(options.window_background, product_window_background());
    assert!(options
        .titlebar
        .as_ref()
        .is_some_and(|titlebar| titlebar.appears_transparent
            && titlebar.traffic_light_position
                == crate::platform::auxiliary_window_traffic_light_position()
            && titlebar.title.as_deref() == Some("JSON Workspace")));
    assert_eq!(
        options.window_min_size,
        Some(size(
            px(metrics::LAUNCHER_REFLOW_WIDTH),
            px(crate::ui::TOOL_WINDOW_MIN_HEIGHT),
        ))
    );
}

#[gpui_kit::test]
fn tasks_restore_launcher_waits_for_the_tasks_window_update_to_finish(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (_main_window, main_launcher) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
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
    let main_launcher = main_launcher.downgrade();
    let (tasks_window, tasks_shell) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        move |window, cx| {
            let launcher =
                cx.new(|cx| LauncherView::tasks_window(window, cx, live, crate::l10n::Locale::En));
            cx.new(|cx| ToolWindowView::new(launcher, main_launcher, window, cx))
        },
    );

    cx.update_window(tasks_window, |_, window, cx| {
        tasks_shell.update(cx, |shell, cx| {
            shell.launcher.update(cx, |launcher, cx| {
                launcher.prepare_tasks_launcher_restore_for_test();
                launcher.handle_tasks_navigation_key("enter", false, window, cx);
            });
        });
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn clipboard_shelf_uses_a_resizable_normal_window_before_floating_configuration(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let options = cx.update(shelf_window_options);
    assert!(options.show);
    assert!(options.focus);
    assert!(options.is_resizable);
    assert!(options.is_minimizable);
    assert!(matches!(options.kind, WindowKind::Normal));
    assert_eq!(options.window_min_size, Some(size(px(360.), px(360.))));
    assert_eq!(
        options.window_bounds.map(|b| b.get_bounds().size),
        Some(size(px(458.), px(408.5)))
    );
    assert_eq!(
        options
            .titlebar
            .as_ref()
            .and_then(|titlebar| titlebar.traffic_light_position),
        crate::platform::auxiliary_window_traffic_light_position()
    );
}

#[gpui_kit::test]
fn native_settings_close_keeps_the_window_open_for_an_unsaved_draft(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, shell) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        |window, cx| {
            let launcher = cx.new(|cx| LauncherView::new(window, cx));
            cx.new(|_| ProductShell::new(launcher, None))
        },
    );

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        shell.update(cx, |shell, cx| {
            shell.launcher.update(cx, |launcher, cx| {
                launcher.open_settings(window, cx);
            });
        });
        window.render_frame(cx);
        window.click("settings-category-shortcuts", cx);
        window.render_frame(cx);
        window.click("current-shortcut-record", cx);
        window.press("ctrl-alt-m", cx);
        window.render_frame(cx);
    })
    .unwrap();

    let mut visual = VisualTestContext::from_window(window, cx);
    assert!(
        !visual.simulate_close(),
        "the product window must remain alive as a background app"
    );
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("settings-surface").is_some());
        assert!(
            window.try_find("discard-settings").is_some(),
            "native close must use the dirty-settings close route"
        );
    });
}

#[test]
fn startup_worker_delivers_its_failure_to_the_receiver() {
    let receiver = start_runtime_worker(|| Err(anyhow::anyhow!("synthetic startup failure")))
        .expect("startup worker starts");
    let startup = receiver.blocking_recv().expect("worker sent a result");
    assert_eq!(
        startup.err().expect("startup failed").to_string(),
        "synthetic startup failure"
    );
}

#[gpui_kit::test]
fn closing_a_tool_releases_only_the_pair_for_that_window(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let open = |cx: &mut TestAppContext| {
        open_window(
            cx,
            WindowOptions {
                show: false,
                focus: false,
                ..Default::default()
            },
            |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
        )
    };
    let (old, launcher) = open(cx);
    let (shelf, shelf_view) = open(cx);
    let (tasks, tasks_view) = open(cx);
    let mut shell = ProductShell::new(launcher, None);
    shell.shelf = Some(AuxiliaryWindow {
        window: shelf,
        launcher: shelf_view,
    });
    shell.tasks = Some(AuxiliaryWindow {
        window: tasks,
        launcher: tasks_view,
    });
    shell.forget_closed_window(old.window_id());
    assert!(shell.shelf.is_some() && shell.tasks.is_some());
    shell.forget_closed_window(tasks.window_id());
    assert!(shell.shelf.is_some() && shell.tasks.is_none());
    shell.forget_closed_window(shelf.window_id());
    assert!(shell.shelf.is_none());
}

#[gpui_kit::test]
fn stale_presentation_epoch_or_hidden_window_suppresses_late_show(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (main_window, launcher) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let (other_window, _) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let shell = cx.update(|cx| cx.new(|_| ProductShell::new(launcher.clone(), None)));
    let epoch = cx.update(|cx| shell.read(cx).activation_epoch.clone());

    let mut async_cx = cx.to_async();
    async_cx.update(|cx| {
        launcher.update(cx, |view, _| view.set_presented_for_test(true));
    });
    let target = epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    assert!(events::should_apply_main_presentation(
        main_window,
        &launcher,
        &epoch,
        target,
        &mut async_cx,
    ));
    // Wrong window identity is rejected.
    assert!(!events::should_apply_main_presentation(
        other_window,
        &launcher,
        &epoch,
        target,
        &mut async_cx,
    ));
    // Advancing epoch (e.g. hide_launcher or newer wake) rejects stale show/focus.
    async_cx.update(|cx| {
        shell.update(cx, |shell, cx| shell.hide_launcher(cx));
    });
    assert!(!events::should_apply_main_presentation(
        main_window,
        &launcher,
        &epoch,
        target,
        &mut async_cx,
    ));
}

#[gpui_kit::test]
fn all_four_window_classes_sync_on_appearance_and_skip_redundant_initial_writes(
    cx: &mut TestAppContext,
) {
    let _guard = crate::platform::test_material_lock();
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    cx.update(gpui_kit::init);
    let (_, launcher) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: product_window_background(),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let (shelf_window, shelf_view) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: product_window_background(),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let (tasks_window, tasks_view) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: product_window_background(),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let (tool_window, tool_view) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_background: product_window_background(),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    let shell = cx.update(|cx| {
        launcher.update(cx, |main, _| {
            main.register_tool_window_for_test("text.pad.1", tool_window, tool_view.downgrade());
        });
        cx.new(|_| {
            let mut shell = ProductShell::new(launcher.clone(), None);
            shell.shelf = Some(AuxiliaryWindow {
                window: shelf_window,
                launcher: shelf_view.clone(),
            });
            shell.tasks = Some(AuxiliaryWindow {
                window: tasks_window,
                launcher: tasks_view.clone(),
            });
            shell
        })
    });

    // Dark <-> Light toggle without changing Blurred writes 0 times across all 4 windows.
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Dark,
        false,
        false,
        false,
    );
    cx.update(|cx| shell.update(cx, |shell, cx| shell.apply_appearance(cx)));
    for view in [&launcher, &shelf_view, &tasks_view, &tool_view] {
        cx.update(|cx| assert_eq!(view.read(cx).background_update_count(), 0));
    }

    // Enabling effect_unavailable switches all 4 windows once to Opaque fallback.
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Dark,
        false,
        false,
        true,
    );
    cx.update(|cx| shell.update(cx, |shell, cx| shell.apply_appearance(cx)));
    for view in [&launcher, &shelf_view, &tasks_view, &tool_view] {
        cx.update(|cx| assert_eq!(view.read(cx).background_update_count(), 1));
    }
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
}
