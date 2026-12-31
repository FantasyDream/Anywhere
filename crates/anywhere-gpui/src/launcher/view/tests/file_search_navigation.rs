use super::*;
use anywhere_protocol::{Availability, CandidatePresentation, IconDescriptor, LauncherState};

fn prepare_search(
    cx: &mut TestAppContext,
    matches: bool,
) -> (AnyWindowHandle, Entity<LauncherView>, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    // The tests deliver their own snapshots. Keep the host runtime on this thread
    // so a real worker cannot wake GPUI in the middle of a controlled reply.
    let live = LiveLauncher::open_at_with_manual_runtime(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            directory.path().join("data"),
            directory.path().join("plugins"),
        ),
    )
    .unwrap();
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(Arc::new(live));
        view.preferences.file_search_enabled = true;
        view.input_mode = InputMode::Search;
        set_input_value(view.search_input(), "Code", window, cx);
        view.apply_state(search_snapshot(1, matches), cx);
        if matches {
            view.model.select_row(1);
        }
        view.focus_launcher_input(window, cx);
    });
    (window, view, directory)
}

fn search_snapshot(revision: u32, matches: bool) -> LauncherState {
    let candidates = if matches {
        ["code", "code-insiders"]
            .into_iter()
            .map(|id| CandidatePresentation {
                id: id.into(),
                kind: CandidateKind::Application,
                is_menu: false,
                file_kind: None,
                title: id.into(),
                localized_titles: Default::default(),
                subtitle: None,
                shortcut: None,
                icon: IconDescriptor { key: "app".into() },
                score: 1.,
                group_id: "applications".into(),
                availability: Availability::enabled(),
                command_id: None,
                bundle_id: None,
                owning_app: None,
                menu_path: Vec::new(),
                context_keys: Vec::new(),
                execution_context_id: None,
                execution_target_label: None,
                primary_action: false,
                section_label: None,
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    LauncherState {
        revision,
        input: "Code".into(),
        candidates: candidates.into(),
        ..Default::default()
    }
}

#[gpui_kit::test]
fn launcher_file_search_keeps_query_and_restores_selection_after_file_results(
    cx: &mut TestAppContext,
) {
    let (window, view, _directory) = prepare_search(cx, true);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("launcher-search-files").is_some());
        assert!(window.try_find("launcher-empty-recovery").is_none());
    });

    cx.update_window(window, |_, window, cx| window.press("enter", cx))
        .unwrap();
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::Launcher);
        assert_eq!(view.model.query, "Code");
        assert_eq!(view.model.selection_id(), Some("code-insiders"));
        assert_eq!(
            view.notice.as_deref(),
            Some(l10n::running_action(view.locale, "code-insiders").as_str())
        );
    });
    dispatch_shortcut(cx, window, "shift-enter");
    let (late_file, late_reply) = tokio::sync::oneshot::channel();
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert_eq!(view.screen, Screen::FileSearch);
        assert_eq!(view.model.query, "Code");
        assert_eq!(view.search_input().read(cx).value().as_ref(), "Code");
        assert!(!view.file_search.browsing);
        assert!(view.model.rows.is_empty());
        view.model.rows = vec![file_row("file", "Code-review.md")].into();
        view.model.set_query("review".into());
        // The file request may still have a reply in flight when the user leaves.
        view.poll_launcher_snapshot(late_reply, view.live_state.generation, None, cx);
        view.go_back(window, cx);
        assert_eq!(view.screen, Screen::Launcher);
        assert_eq!(view.model.query, "Code");
        assert!(
            view.model.rows.is_empty(),
            "file rows cannot act as launcher rows"
        );
        view.apply_state(search_snapshot(view.live_state.request_revision, true), cx);
        assert_eq!(view.model.selection_id(), Some("code-insiders"));
        assert_eq!(view.search_input().read(cx).value().as_ref(), "Code");
    });
    late_file
        .send(Err("late file request failed".into()))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(view.read(cx).notice.is_none()));

    render_and_update(cx, window, |window, cx| {
        window.click("launcher-search-files", cx);
    });
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::FileSearch));
}

#[gpui_kit::test]
fn launcher_file_search_does_not_take_shift_enter_from_an_ime_preedit(cx: &mut TestAppContext) {
    let (window, view, _directory) = prepare_search(cx, true);
    render_and_update(cx, window, |window, cx| {
        let bounds = window.find("launcher-search-input-slot").bounds();
        let input = view.read(cx).search_input().clone();
        let handler = gpui_kit::ElementInputHandler::new(bounds, input);
        let mut ime = gpui_kit::test::TestInput::new(handler, window);
        ime.compose_text(None, "wen", Some(3..3), cx);
        assert!(ime.marked_text_range(cx).is_some());
    });

    dispatch_shortcut(cx, window, "shift-enter");
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::Launcher));
}

#[gpui_kit::test]
fn launcher_file_search_uses_empty_recovery_only_for_the_current_global_query(
    cx: &mut TestAppContext,
) {
    let (window, view, _directory) = prepare_search(cx, false);
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, _| {
            assert_eq!(
                view.launcher_empty_action(),
                Some(LauncherEmptyAction::SearchFiles)
            );
            view.model.set_query("pending".into());
            assert_eq!(view.launcher_empty_action(), None);
            view.model.set_query("Code".into());
            view.model.select_scope(Some("app.editor".into()));
            assert_eq!(
                view.launcher_empty_action(),
                Some(LauncherEmptyAction::SearchAllScopes)
            );
            view.model.select_scope(None);
            view.preferences.file_search_enabled = false;
            assert_eq!(view.launcher_empty_action(), None);
            view.preferences.file_search_enabled = true;
            view.input_mode = InputMode::Content;
            assert_eq!(view.launcher_empty_action(), None);
            view.input_mode = InputMode::Search;
        });
        window.render_frame(cx);
        assert!(window.try_find("launcher-search-files").is_none());
        assert!(window.try_find("launcher-empty-recovery").is_some());
    });
    cx.update_window(window, |_, window, cx| window.press("enter", cx))
        .unwrap();
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::FileSearch);
        assert_eq!(view.model.query, "Code");
    });
}

#[gpui_kit::test]
fn launcher_file_search_accepts_shift_enter_with_no_matches(cx: &mut TestAppContext) {
    let (window, view, _directory) = prepare_search(cx, false);
    update_view_in_window(cx, window, &view, |view, _, _| {
        view.preferences.file_search_enabled = false;
    });
    dispatch_shortcut(cx, window, "shift-enter");
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::Launcher));

    update_view_in_window(cx, window, &view, |view, _, _| {
        view.preferences.file_search_enabled = true;
    });
    dispatch_shortcut(cx, window, "shift-enter");
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::FileSearch);
        assert_eq!(view.model.query, "Code");
    });
}

#[gpui_kit::test]
fn file_actions_follow_browsing_and_return_stays_on_the_row(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        view.screen = Screen::FileSearch;
        view.file_search.browsing = false;
        view.model.rows = vec![file_row("file", "Report.md")].into();
        view.model.select_row(0);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _| {
        assert!(window.try_find("file-search-footer").is_none());
        assert!(window.try_find("candidate-0-primary").is_none());
        assert!(window.try_find("candidate-0-preview").is_none());
        assert!(window.try_find("candidate-0-actions").is_none());
    });
    update_view(cx, &view, |view, cx| {
        view.file_search.browsing = true;
        cx.notify();
    });
    render_and_update(cx, window, |window, _| {
        assert!(window.try_find("file-search-footer").is_none());
        assert!(window.try_find("candidate-0-primary").is_none());
        assert!(window.try_find("candidate-0-preview").is_some());
    });
}
