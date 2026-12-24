use super::*;
use crate::launcher::home_tools::{HomeOverlay, HomeRegion, ToolIntent, ToolSourceChoice};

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
                tool_id: "core.browser.tabs".to_owned(),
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
            }
        );
        let _ = window;
    });
}
