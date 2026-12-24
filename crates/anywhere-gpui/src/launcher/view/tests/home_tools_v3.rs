use super::*;
use crate::launcher::home_tools::{
    HomeOverlay, HomeRegion, SourceChoiceKind, ToolIntent, ToolSourceChoice,
};

fn action_candidate(id: &str, title: &str) -> anywhere_protocol::CandidatePresentation {
    anywhere_protocol::CandidatePresentation {
        id: id.into(),
        kind: CandidateKind::Action,
        is_menu: false,
        file_kind: None,
        group_id: "general".into(),
        title: title.into(),
        localized_titles: Default::default(),
        subtitle: Some("Sub".into()),
        shortcut: None,
        icon: anywhere_protocol::IconDescriptor {
            key: "action".into(),
        },
        score: 1.0,
        availability: anywhere_protocol::Availability::enabled(),
        menu_path: Vec::new(),
        command_id: None,
        bundle_id: None,
        owning_app: None,
        context_keys: Vec::new(),
        execution_context_id: None,
        execution_target_label: None,
        primary_action: false,
        section_label: None,
    }
}

#[gpui_kit::test]
fn v3_home_quick_tools_recent_heading_compact_and_anchor(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Search;
        view.home_state.current.compact = false;
        view.model.apply(anywhere_protocol::LauncherState {
            session_id: 1,
            revision: 1,
            has_usage: false,
            candidates: (0..5)
                .map(|i| action_candidate(&format!("recent-{i}"), &format!("Action {i}")))
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        });
        view.model.select_row(2);
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(696.), px(408.)));
        assert!(window.try_find("home-quick-tools").is_some());
        assert!(window.try_find("home-footer").is_some());
        let heading = window.find("launcher-result-heading");
        assert_eq!(
            heading.label().unwrap_or_default(),
            l10n::suggested_label(view.read(cx).locale)
        );
        assert_eq!(window.find("candidate-0").bounds().size.height, px(40.));

        // Focus QuickTools: recent list must lose active selection state while preserving anchor.
        view.update(cx, |view, cx| {
            view.focus_quick_tool_slot(1, cx);
            assert!(view.quick_tool_region_active());
            view.capture_home_return_anchor(Some("clip".to_owned()));
            view.model.select_row(0);
            view.restore_home_return_anchor();
            assert_eq!(view.model.selection_id(), Some("recent-2"));
            assert_eq!(view.home_state.region, HomeRegion::QuickTools);
            assert_eq!(view.home_state.active_tool_id.as_deref(), Some("clip"));
        });
    });

    // Updating has_usage flips heading to Recent; compact mode hides quick tools & footer.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.home_state.region = HomeRegion::Results;
        view.model.apply(anywhere_protocol::LauncherState {
            session_id: 1,
            revision: 2,
            has_usage: true,
            candidates: (0..5)
                .map(|i| action_candidate(&format!("recent-{i}"), &format!("Action {i}")))
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        });
        cx.notify();
        view.dispatch_tool_intent(ToolIntent::ToggleCompact, window, cx);
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(696.), px(66.)));
        assert!(window.try_find("home-quick-tools").is_none());
        assert!(window.try_find("home-footer").is_none());
        view.update(cx, |view, cx| {
            view.home_state.set_compact(false);
            assert!(!view.home_tools_visible() || view.model.has_real_usage());
            cx.notify();
        });
    });
}

#[gpui_kit::test]
fn v3_home_tool_permissions_ambiguous_sources_and_stale_callback(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            dir.path().join("data"),
            dir.path().join("plugins"),
        ),
    )
    .unwrap();
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(Arc::new(live));
        view.presence.presented = true;
        view.input_mode = InputMode::Search;
        view.preferences.file_search_enabled = false;
        let catalog = view.home_tool_catalog();
        let files = catalog.iter().find(|tool| tool.id == "files").unwrap();
        assert!(!files.available);
        assert!(files.unavailable_reason.is_some());

        // Ambiguous resolution -> opens SourceChoice overlay without executing.
        view.live_state.session_id = Some(9);
        view.shortcuts.resolve_generation = 4;
        view.home_state.pending_resolve_seq = 2;
        view.shortcuts.resolving = Some("core.browser.tabs".to_owned());
        view.shortcuts.resolving_screen = Some(Screen::Launcher);
        let state = Arc::new(anywhere_protocol::LauncherState {
            session_id: 9,
            revision: 3,
            ..Default::default()
        });
        // Stale resolve_generation must be ignored without changing overlay.
        view.apply_home_command_resolution(
            3,
            2,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "core.browser.tabs".to_owned(),
            Ok(anywhere_core::application::BindingResolution {
                state: state.clone(),
                candidates: vec![
                    action_candidate("chrome", "Google Chrome"),
                    action_candidate("edge", "Microsoft Edge"),
                ],
                requires_choice: true,
            }),
            cx,
        );
        assert_eq!(view.home_state.overlay, HomeOverlay::None);

        // Matching generation/session opens SourceChoice cleanly.
        view.apply_home_command_resolution(
            4,
            2,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "core.browser.tabs".to_owned(),
            Ok(anywhere_core::application::BindingResolution {
                state,
                candidates: vec![
                    action_candidate("chrome", "Google Chrome"),
                    action_candidate("edge", "Microsoft Edge"),
                ],
                requires_choice: true,
            }),
            cx,
        );
        assert_eq!(
            view.home_state.overlay,
            HomeOverlay::SourceChoice {
                tool_id: "browser".to_owned(),
                options: vec![
                    ToolSourceChoice {
                        id: "chrome".to_owned(),
                        label: "Google Chrome".to_owned(),
                        detail: Some("Sub".to_owned()),
                    },
                    ToolSourceChoice {
                        id: "edge".to_owned(),
                        label: "Microsoft Edge".to_owned(),
                        detail: Some("Sub".to_owned()),
                    },
                ],
                selected: 0,
                kind: SourceChoiceKind::Candidate {
                    session_id: 9,
                    revision: 3,
                },
            }
        );
        let _ = window;
    });
}

#[gpui_kit::test]
fn v3_home_06_quick_tool_selection_contrast_and_inactive_row_primary(cx: &mut TestAppContext) {
    struct ToolStripProbe(crate::launcher::components::ToolStripItem);

    impl gpui_kit::Render for ToolStripProbe {
        fn render(
            &mut self,
            _window: &mut gpui_kit::Window,
            _cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            div()
                .size_full()
                .child(crate::launcher::components::render_tool_strip_item(
                    0, &self.0, true, true, 1.0,
                ))
        }
    }

    let _guard = crate::platform::test_material_lock();
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    let (expected_icon, expected_label) =
        crate::launcher::components::tool_strip::tool_strip_item_colors(true, false, true);
    assert_eq!(expected_icon, crate::ui::theme::selection_ink());
    assert_eq!(expected_label, crate::ui::theme::selection_ink());
    cx.update(gpui_kit::init);
    cx.update(crate::ui::component_theme::install_component_theme);
    let item = crate::launcher::components::ToolStripItem {
        id: "clip".into(),
        title: "Clipboard".into(),
        icon: crate::launcher::components::ToolIconKind::Clipboard,
        enabled: true,
        muted_icon: false,
        disabled_reason: None,
    };
    let (probe_win, _) = open_hidden_window(cx, |_, cx| cx.new(|_| ToolStripProbe(item)));
    render_and_update(cx, probe_win, |window, _cx| {
        let quads = window.painted_quads();
        let selection_fill: gpui_kit::Background = crate::ui::theme::selection_fill().into();
        let selection_ink = crate::ui::theme::selection_ink();
        assert!(
            quads.iter().any(|q| q.background == selection_fill),
            "active enabled quick tool must paint selection_fill"
        );
        assert!(
            quads.iter().any(|q| q.border_color == selection_ink),
            "focused active quick tool must paint selection_ink focus border"
        );
    });

    // When focus moves to QuickTools, inactive recent row must not render candidate-N-primary.
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Search;
        view.home_state.current.compact = false;
        view.model.apply(anywhere_protocol::LauncherState {
            session_id: 1,
            revision: 1,
            has_usage: true,
            candidates: (0..4)
                .map(|i| action_candidate(&format!("recent-{i}"), &format!("Action {i}")))
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        });
        view.model.select_row(2);
        view.focus_quick_tool_slot(0, cx);
        let _ = window;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert!(
            window.try_find("candidate-2-primary").is_none(),
            "inactive recent row must not show primary Enter chip while QuickTools is active"
        );
    });
}

#[gpui_kit::test]
fn v3_home_07_edit_pins_and_all_tools_keyboard_grid_selection(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.presence.presented = true;
        view.dispatch_tool_intent(
            ToolIntent::OpenEditPins {
                origin_tool: "snips".to_owned(),
            },
            window,
            cx,
        );
    });
    let expected_origin = read_view(cx, &view, |view, _| {
        view.home_tool_catalog()
            .iter()
            .position(|t| t.id == "snips")
            .unwrap()
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.home_state.overlay,
            HomeOverlay::EditPins {
                origin_tool: "snips".to_owned(),
                selected_index: expected_origin,
            }
        );
    });
    // Down in 2-column EditPins moves by +2 (wrapping modulo catalog len).
    let len = read_view(cx, &view, |view, _| view.home_tool_catalog().len());
    update_window(cx, window, |window, cx| {
        window.press("down", cx);
        window.render_frame(cx);
    });
    read_view(cx, &view, |view, _| match view.home_state.overlay {
        HomeOverlay::EditPins { selected_index, .. } => {
            let expected = if expected_origin + 2 < len {
                expected_origin + 2
            } else {
                expected_origin % 2
            };
            assert_eq!(
                selected_index, expected,
                "EditPins Down must move by 2 columns"
            );
        }
        ref other => panic!("unexpected overlay {other:?}"),
    });

    // Down in 3-column AllTools moves by +3.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.dispatch_tool_intent(ToolIntent::OpenAllTools, window, cx);
    });
    update_window(cx, window, |window, cx| {
        window.press("down", cx);
        window.render_frame(cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.home_state.overlay,
            HomeOverlay::AllTools { selected_index: 3 },
            "AllTools Down must move by 3 columns"
        );
    });
}

#[gpui_kit::test]
fn v3_home_08_disabled_files_tool_blocks_all_entry_paths(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                dir.path().join("data"),
                dir.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(live.clone());
        view.live_state.session_id = Some(42);
        view.presence.presented = true;
        view.input_mode = InputMode::Search;
        view.preferences.file_search_enabled = false;
        let _ = window;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);

    // 1. Clicking disabled files quick tool must not resolve or call wait_command_binding.
    render_and_update(cx, window, |window, cx| {
        window.click("home-tool-0-files", cx);
    });
    assert_eq!(live.launcher_diagnostics().wait_command_binding_calls, 0);

    // 2. Keyboard Enter on disabled files quick tool must not call wait_command_binding.
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.focus_quick_tool_slot(0, cx);
    });
    update_window(cx, window, |window, cx| {
        window.press("enter", cx);
        window.render_frame(cx);
    });
    assert_eq!(live.launcher_diagnostics().wait_command_binding_calls, 0);

    // 3. AllTools click/Enter on disabled files must not call wait_command_binding.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.dispatch_tool_intent(ToolIntent::OpenAllTools, window, cx);
    });
    render_and_update(cx, window, |window, cx| {
        window.click("all-tools-files", cx);
    });
    assert_eq!(live.launcher_diagnostics().wait_command_binding_calls, 0);

    // 4. EditPins MUST still allow unpinning disabled files tool.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.dispatch_tool_intent(
            ToolIntent::OpenEditPins {
                origin_tool: "files".to_owned(),
            },
            window,
            cx,
        );
    });
    render_and_update(cx, window, |window, cx| {
        window.click("edit-pin-files", cx);
    });
    read_view(cx, &view, |view, _| {
        assert!(!view
            .home_state
            .current
            .tool_ids
            .iter()
            .any(|id| id == "files"));
    });
}

#[gpui_kit::test]
fn v3_home_09_source_choice_detail_anchor_and_candidate_execution(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                dir.path().join("data"),
                dir.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.live = Some(live.clone());
        view.live_state.session_id = Some(9);
        view.presence.presented = true;
        view.input_mode = InputMode::Search;
        view.shortcuts.resolve_generation = 4;
        view.home_state.pending_resolve_seq = 2;
        view.shortcuts.resolving = Some("core.browser.tabs".to_owned());
        view.shortcuts.resolving_screen = Some(Screen::Launcher);
        let state = Arc::new(anywhere_protocol::LauncherState {
            session_id: 9,
            revision: 7,
            ..Default::default()
        });
        let mut c1 = action_candidate("cand-chrome", "Open Tab");
        c1.subtitle = Some("Google Chrome".into());
        let mut c2 = action_candidate("cand-edge", "Open Tab");
        c2.subtitle = Some("Microsoft Edge".into());
        view.apply_home_command_resolution(
            4,
            2,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "core.browser.tabs".to_owned(),
            Ok(anywhere_core::application::BindingResolution {
                state,
                candidates: vec![c1, c2],
                requires_choice: true,
            }),
            cx,
        );
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert!(
            window.try_find("home-source-choice-0-detail").is_some(),
            "SourceChoice must render detail subtitle"
        );
        window.click("home-source-choice-1", cx);
        // Second click on already-closed overlay must not execute a second time.
        view.update(cx, |view, cx| {
            view.dispatch_tool_intent(
                ToolIntent::ChooseSource {
                    tool_id: "browser".to_owned(),
                    source_id: "cand-edge".to_owned(),
                },
                window,
                cx,
            );
        });
    });
    assert_eq!(live.launcher_diagnostics().wait_command_binding_calls, 0);
    assert_eq!(
        live.launcher_diagnostics().execute_calls,
        vec![(7, "cand-edge".to_owned())]
    );
    read_view(cx, &view, |view, _| {
        assert_eq!(
            view.home_state
                .return_anchor
                .as_ref()
                .and_then(|a| a.tool_id.as_deref()),
            Some("browser")
        );
    });

    // Single requires_choice candidate + hidden window guard.
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.shortcuts.resolve_generation = 5;
        view.home_state.pending_resolve_seq = 3;
        view.shortcuts.resolving = Some("core.browser.bookmarks".to_owned());
        view.shortcuts.resolving_screen = Some(Screen::Launcher);
        let state = Arc::new(anywhere_protocol::LauncherState {
            session_id: 9,
            revision: 8,
            ..Default::default()
        });
        view.apply_home_command_resolution(
            5,
            3,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "core.browser.bookmarks".to_owned(),
            Ok(anywhere_core::application::BindingResolution {
                state,
                candidates: vec![action_candidate("cand-only", "Only Source")],
                requires_choice: true,
            }),
            cx,
        );
        assert!(matches!(
            view.home_state.overlay,
            HomeOverlay::SourceChoice { .. }
        ));
    });
    render_and_update(cx, window, |window, cx| {
        window.press("enter", cx);
    });
    assert_eq!(
        live.launcher_diagnostics().execute_calls,
        vec![(7, "cand-edge".to_owned()), (8, "cand-only".to_owned())]
    );

    // Hidden launcher or changed session rejects ChooseSource execution.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.shortcuts.resolve_generation = 6;
        view.home_state.pending_resolve_seq = 4;
        view.shortcuts.resolving = Some("core.browser.bookmarks".to_owned());
        view.shortcuts.resolving_screen = Some(Screen::Launcher);
        let state = Arc::new(anywhere_protocol::LauncherState {
            session_id: 9,
            revision: 9,
            ..Default::default()
        });
        view.apply_home_command_resolution(
            6,
            4,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "core.browser.bookmarks".to_owned(),
            Ok(anywhere_core::application::BindingResolution {
                state,
                candidates: vec![action_candidate("cand-hidden", "Hidden")],
                requires_choice: true,
            }),
            cx,
        );
        view.presence.presented = false;
        view.dispatch_tool_intent(
            ToolIntent::ChooseSource {
                tool_id: "browser".to_owned(),
                source_id: "cand-hidden".to_owned(),
            },
            window,
            cx,
        );
    });
    assert_eq!(live.launcher_diagnostics().execute_calls.len(), 2);
}
