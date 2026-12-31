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
        title: title.into(),
        localized_titles: std::collections::BTreeMap::new(),
        subtitle: Some("Tool".into()),
        shortcut: None,
        icon: anywhere_protocol::IconDescriptor {
            key: "command".into(),
        },
        score: 100.0,
        group_id: "anywhere".into(),
        availability: anywhere_protocol::Availability::enabled(),
        command_id: Some(id.into()),
        bundle_id: None,
        owning_app: None,
        menu_path: Vec::new(),
        context_keys: Vec::new(),
        execution_context_id: None,
        execution_target_label: None,
        primary_action: false,
        section_label: None,
    }
}

#[gpui_kit::test]
fn launcher_height_matches_exact_candidate_rows_and_caps_at_seven(cx: &mut TestAppContext) {
    let (_, view) = open_view(cx);
    let height_for = |cx: &mut TestAppContext, count: usize| {
        update_view(cx, &view, |view, cx| {
            view.input_mode = InputMode::Search;
            view.model.set_query("a".to_owned());
            view.model.scopes.clear();
            view.model.rows = (0..count)
                .map(|idx| file_row(&format!("r-{idx}"), &format!("Result {idx}")))
                .collect();
            cx.notify();
        });
        f32::from(read_view(cx, &view, |view, _| {
            view.desired_window_size().height
        }))
    };

    let h1 = height_for(cx, 1);
    let h2 = height_for(cx, 2);
    let h5 = height_for(cx, 5);
    let h7 = height_for(cx, 7);
    let h10 = height_for(cx, 10);
    let row_h = components::RowKind::Search.height_at(1.0);
    assert!((h2 - h1 - row_h).abs() < 0.5, "h1={h1} h2={h2} row={row_h}");
    assert!(
        (h5 - h1 - 4.0 * row_h).abs() < 0.5,
        "h1={h1} h5={h5} row={row_h}"
    );
    assert!(
        (h7 - h1 - 6.0 * row_h).abs() < 0.5,
        "h1={h1} h7={h7} row={row_h}"
    );
    assert!(
        (h10 - h7).abs() < 0.5,
        "10 rows should cap cleanly at 7 visible rows: h7={h7} h10={h10}"
    );
}

#[gpui_kit::test]
fn current_app_launcher_shows_unified_header_and_optional_target_context_strip(
    cx: &mut TestAppContext,
) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Environment;
        view.model.scopes = vec![crate::launcher::LauncherScope {
            id: "app.calc".into(),
            label: "Calculator".into(),
            is_current_app: true,
        }];
        view.model.rows = vec![file_row("paste", "Paste")].into();
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("launcher-back").is_none());
        assert!(window.try_find("launcher-current-app-label").is_some());
        assert!(window.try_find("launcher-current-app-context").is_none());
        let h_no_ctx = f32::from(view.read(cx).desired_window_size().height);
        view.update(cx, |view, cx| {
            view.apply_state(
                anywhere_protocol::LauncherState {
                    session_id: 1,
                    revision: 2,
                    context_complete: true,
                    context_summary: vec![anywhere_protocol::ContextPresentation {
                        id: "ctx-1".into(),
                        type_id: "core.directory".into(),
                        label: "Anywhere".into(),
                        detail: "/Users/demo/Github/Anywhere".into(),
                        source: anywhere_protocol::ContextSource::FinderSelection,
                        key: "finder:Anywhere".into(),
                        root_key: "finder:Anywhere".into(),
                        icon_key: "folder".into(),
                        capabilities: Vec::new(),
                        candidate_ids: Vec::new(),
                        primary_candidate_id: None,
                    }],
                    scopes: vec![anywhere_protocol::ScopeEntry {
                        id: "app.finder".into(),
                        label: "Finder".into(),
                        is_current_app: true,
                    }],
                    candidates: vec![{
                        let mut candidate = action_candidate("git.status", "Git Status");
                        candidate.group_id = "app.finder".into();
                        candidate
                    }]
                    .into(),
                    ..Default::default()
                },
                cx,
            );
            view.model.loading = false;
            view.model.rows = vec![file_row("git.status", "Git Status")].into();
        });
        let h_with_ctx = f32::from(view.read(cx).desired_window_size().height);
        assert!(
            (h_with_ctx - h_no_ctx - metrics::PAGE_TOOLBAR_HEIGHT).abs() < 0.5,
            "context strip should add exact toolbar height: no_ctx={h_no_ctx} with_ctx={h_with_ctx}"
        );
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("launcher-current-app-context").is_some());
    });
}

#[gpui_kit::test]
fn source_choice_overlay_handles_ambiguity_stale_callbacks_and_execution(cx: &mut TestAppContext) {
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
    let state = Arc::new(anywhere_protocol::LauncherState {
        session_id: 42,
        revision: 9,
        ..Default::default()
    });
    let mut chrome = action_candidate("cand.chrome", "Google Chrome");
    chrome.subtitle = Some("Work Profile".into());
    let mut edge = action_candidate("cand.edge", "Microsoft Edge");
    edge.subtitle = Some("Personal Profile".into());
    let resolution = anywhere_core::application::BindingResolution {
        state,
        candidates: vec![chrome, edge],
        requires_choice: true,
    };

    update_view_in_window(cx, window, &view, |view, cx, _window| {
        view.live = Some(live.clone());
        view.live_state.session_id = Some(42);
        view.presence.presented = true;
        view.home_state.pending_resolve_seq = 1;
        view.shortcuts.resolve_generation = 1;
        view.shortcuts.resolving = Some("browser.workbench".to_owned());
        view.shortcuts.resolving_screen = Some(Screen::Launcher);

        // Stale generation is ignored.
        view.apply_home_command_resolution(
            0,
            1,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "browser.workbench".to_owned(),
            Ok(resolution.clone()),
            cx,
        );
        assert_eq!(view.home_state.overlay, HomeOverlay::None);

        // Matching generation/session opens SourceChoice cleanly.
        view.apply_home_command_resolution(
            1,
            1,
            Screen::Launcher,
            String::new(),
            "browser".to_owned(),
            "browser.workbench".to_owned(),
            Ok(resolution),
            cx,
        );
        assert_eq!(
            view.home_state.overlay,
            HomeOverlay::SourceChoice {
                tool_id: "browser".to_owned(),
                options: vec![
                    ToolSourceChoice {
                        id: "cand.chrome".to_owned(),
                        label: "Google Chrome".to_owned(),
                        detail: Some("Work Profile".to_owned()),
                    },
                    ToolSourceChoice {
                        id: "cand.edge".to_owned(),
                        label: "Microsoft Edge".to_owned(),
                        detail: Some("Personal Profile".to_owned()),
                    },
                ],
                selected: 0,
                kind: SourceChoiceKind::Candidate {
                    session_id: 42,
                    revision: 9,
                },
            }
        );
    });

    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert!(view.read(cx).surface_focus_handle.is_focused(window));
        window.press("x", cx);
        assert_eq!(view.read(cx).model.query, "");
        view.update(cx, |view, cx| {
            view.handle_key_with_repeat("escape", KeyModifiers::default(), true, window, cx);
            view.dispatch_tool_intent(
                ToolIntent::ChooseSource {
                    tool_id: "browser".into(),
                    source_id: "stale".into(),
                },
                window,
                cx,
            );
            assert!(matches!(
                view.home_state.overlay,
                HomeOverlay::SourceChoice { .. }
            ));
        });
        assert!(window.try_find("home-source-choice-0-detail").is_some());
        assert_eq!(
            window
                .find("home-source-choice-hint-confirm")
                .label()
                .unwrap_or_default(),
            format!("↵ {}", l10n::confirm_hint(view.read(cx).locale))
        );
        view.update(cx, |view, cx| {
            view.dispatch_tool_intent(
                ToolIntent::ChooseSource {
                    tool_id: "browser".to_owned(),
                    source_id: "cand.chrome".to_owned(),
                },
                window,
                cx,
            );
        });
    });

    read_view(cx, &view, |view, _| {
        assert_eq!(view.home_state.overlay, HomeOverlay::None);
        assert_eq!(
            view.home_state.return_anchor.as_ref().map(|a| a.region),
            Some(HomeRegion::SearchInput)
        );
    });
    assert_eq!(live.launcher_diagnostics().execute_calls.len(), 1);
}
