use super::*;
use std::cell::RefCell;

#[gpui_kit::test]
fn startup_hotkey_error_survives_settings_refresh_and_offers_retry(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.attach_runtime(
            live.clone(),
            None,
            Some("shortcut is occupied".into()),
            window,
            cx,
        );
        assert_eq!(view.runtime_state, RuntimeState::Ready);
        assert!(view
            .notice
            .as_ref()
            .unwrap()
            .contains("shortcut is occupied"));
        assert!(view
            .registered_preferences()
            .current_app_shortcut
            .is_empty());
        view.presence.presented = true;
        view.screen = Screen::Settings;
        view.notice = None;
        // A successful settings refresh clears transient operation errors.
        // The startup registration diagnostic must survive that refresh.
        view.settings_editor
            .model
            .apply_snapshot(live.settings_snapshot().unwrap());
        assert!(view.settings_editor.model.error.is_none());
        assert!(!view.settings_dirty(cx));
    });
    sync_test_viewport_to_desired(cx, window, &view);
    for locale in [Locale::En, Locale::Zh] {
        update_window(cx, window, |window, cx| {
            view.update(cx, |view, _| view.locale = locale);
            window.render_frame(cx);
            assert!(window.try_find("settings-hotkey-error").is_some());
            assert!(window.try_find("save-settings").is_some());
            assert_eq!(
                window.find("save-settings").label(),
                Some(l10n::retry_shortcuts(locale).as_str())
            );
            assert!(view
                .read(cx)
                .hotkey_error_message()
                .unwrap()
                .contains("shortcut is occupied"));
        });
    }
}

#[gpui_kit::test]
fn saving_preferences_cannot_publish_unregistered_shortcut_hints(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let published = Rc::new(RefCell::new(Vec::new()));
    let observed = published.clone();
    let _subscription = cx.update(|cx| {
        cx.subscribe(&view, move |_, event, _| {
            if let LauncherEvent::PreferencesApplied { preferences, .. } = event {
                observed.borrow_mut().push(preferences.clone());
            }
        })
    });
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Settings;
            view.hotkey_error = Some("manager is unavailable".into());
            view.settings_editor.close_pending = true;
            let desired = view.preferences_from_editors(cx);
            view.apply_preferences_result(desired.clone(), None, cx);
            assert_eq!(view.preferences, desired);
            assert!(view.hotkey_error.is_some());
            assert!(view
                .notice
                .as_ref()
                .unwrap()
                .contains("manager is unavailable"));
        })
    });
    cx.run_until_parked();
    let published = published.borrow();
    assert_eq!(published.len(), 1);
    assert!(published[0].current_app_shortcut.is_empty());
    assert!(published[0].universal_shortcut.is_empty());
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::Settings));
}

#[gpui_kit::test]
fn settings_reactivation_keeps_confirmation_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(view.open_settings(window, cx));
        view.settings_editor.draft.launch_at_login = true;
        assert!(!view.request_settings_exit(SettingsExitIntent::Close, window, cx));
    });
    cx.run_until_parked();

    render_and_update(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            assert!(view
                .settings_editor
                .controls()
                .keep_editing_focus
                .is_focused(window));
            view.settings_editor
                .controls()
                .discard_focus
                .focus(window, cx);
            assert!(view.open_settings(window, cx));
        });
    });
    cx.run_until_parked();

    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            view.focus_settings_navigation(window, cx);
            assert!(view
                .settings_editor
                .controls()
                .discard_focus
                .is_focused(window));

            view.settings_editor
                .controls()
                .focus_handle
                .focus(window, cx);
            view.focus_settings_navigation(window, cx);
            assert!(view
                .settings_editor
                .controls()
                .keep_editing_focus
                .is_focused(window));
        });
        window.press("enter", cx);
    });
    read_view(cx, &view, |view, _| {
        assert!(!view.settings_editor.close_pending);
        assert!(view.settings_editor.draft.launch_at_login);
        assert_eq!(view.screen, Screen::Settings);
    });
}

#[gpui_kit::test]
fn settings_save_takes_precedence_over_a_local_action_binding(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let (key, shortcut) = if cfg!(target_os = "macos") {
        ("cmd-s", "meta+KeyS")
    } else {
        ("ctrl-s", "control+KeyS")
    };
    let binding = ActionShortcutBinding {
        action_id: "core.files.search".into(),
        title: "File Search".into(),
        shortcut: shortcut.into(),
        global: false,
        routes: vec![],
    };
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.preferences.action_shortcuts.push(binding.clone());
        view.settings_editor.draft = view.preferences.clone();
        assert!(view.open_settings(window, cx));
        view.settings_editor.draft.launch_at_login = true;
    });
    dispatch_shortcut(cx, window, key);
    read_view(cx, &view, |view, _| {
        assert!(view.preferences.launch_at_login);
        assert_eq!(view.preferences.action_shortcuts, [binding]);
    });
}

#[gpui_kit::test]
fn web_package_review_isolates_the_package_list_and_cancels_first(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.web.apply(
            ["first", "second"]
                .map(|id| crate::host::WebPackage {
                    source_id: "source".into(),
                    id: id.into(),
                    name: id.into(),
                    version: "1".into(),
                    digest: "digest".into(),
                    entry: "index.html".into(),
                    enabled: true,
                    available: true,
                    rollback: false,
                    builtin: false,
                    permission_count: 0,
                    open_action_id: None,
                    diagnostics: vec![],
                })
                .to_vec(),
        );
        view.web_surface.review = Some(crate::host::WebPackageReview {
            token: "test-token".into(),
            id: "imported".into(),
            name: "Imported".into(),
            version: "1".into(),
            digest: "digest".into(),
            permissions: vec![],
            updating: false,
            same_version: None,
            commands: vec![],
            command_count: 0,
            resolver_count: 0,
            background_action_count: 0,
            permissions_added: vec![],
            permissions_removed: vec![],
            permission_scopes: vec![],
        });
        cx.notify();
    });
    dispatch_shortcut(cx, window, "down");
    cx.update_window(window, |_, window, cx| window.press("enter", cx))
        .unwrap();
    read_view(cx, &view, |view, _| {
        assert_eq!(view.web.selected, 0);
        assert!(view.web_surface.review.is_some());
    });
    dispatch_shortcut(cx, window, "escape");
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::WebPackages);
        assert!(view.web_surface.review.is_none());
    });
    dispatch_shortcut(cx, window, "down");
    cx.update(|cx| assert_eq!(view.read(cx).web.selected, 1));
    dispatch_shortcut(cx, window, "escape");
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::Settings));
}

#[gpui_kit::test]
fn launcher_reveals_a_selected_row_moved_by_a_snapshot(cx: &mut TestAppContext) {
    use anywhere_protocol::{Availability, CandidatePresentation, IconDescriptor, LauncherState};

    let snapshot = |indices: Vec<usize>, snapshot_seq| LauncherState {
        input: "captured".into(),
        revision: 1,
        snapshot_seq,
        candidates: anywhere_protocol::CandidateList::from(
            indices
                .into_iter()
                .map(|index| CandidatePresentation {
                    id: format!("row-{index}"),
                    kind: CandidateKind::Action,
                    is_menu: false,
                    file_kind: None,
                    title: format!("Row {index}"),
                    localized_titles: Default::default(),
                    subtitle: None,
                    shortcut: None,
                    icon: IconDescriptor {
                        key: "action".into(),
                    },
                    score: 1.,
                    group_id: "test".into(),
                    availability: Availability::enabled(),
                    command_id: None,
                    bundle_id: None,
                    owning_app: None,
                    menu_path: vec![],
                    context_keys: vec![],
                    execution_context_id: None,
                    execution_target_label: None,
                    primary_action: false,
                    section_label: None,
                })
                .collect::<Vec<_>>(),
        ),
        ..Default::default()
    };
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.input_mode = InputMode::Content;
        view.apply_state(snapshot((0..7).collect(), 1), cx);
        view.focus_launcher_input(window, cx);
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(648.), px(260.)));
    dispatch_shortcut(cx, window, "up");

    render_and_update(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(view.model.selected, 6);
            assert!(view.scrolls.launcher_base().offset().y < px(-60.));
            view.apply_state(snapshot((0..7).rev().collect(), 2), cx);
            assert_eq!(view.model.selection_id(), Some("row-6"));
            assert_eq!(view.model.selected, 0);
            cx.notify();
        });
        window.render_frame(cx);
        assert!(view.read(cx).scrolls.launcher_base().offset().y >= px(-4.));
    });
}

#[gpui_kit::test]
fn shortcut_resolution_requires_choice_shows_confirmation_without_executing(
    cx: &mut TestAppContext,
) {
    use anywhere_core::application::BindingResolution;
    use anywhere_protocol::{Availability, CandidatePresentation, IconDescriptor, LauncherState};

    let (window, view) = open_view(cx);
    let candidate = CandidatePresentation {
        id: "core.directory.copy:dir:1".into(),
        kind: CandidateKind::Action,
        is_menu: false,
        file_kind: None,
        title: "Copy Directory".into(),
        localized_titles: Default::default(),
        subtitle: Some("/tmp/alpha".into()),
        shortcut: None,
        icon: IconDescriptor {
            key: "folder".into(),
        },
        score: 100.0,
        group_id: "directory".into(),
        availability: Availability::enabled(),
        command_id: Some("core.directory.copy".into()),
        bundle_id: None,
        owning_app: None,
        menu_path: Vec::new(),
        context_keys: Vec::new(),
        execution_context_id: None,
        execution_target_label: None,
        primary_action: false,
        section_label: None,
    };
    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.shortcuts.resolve_generation = 1;
        view.shortcuts.resolving = Some("core.directory.copy".into());
        view.apply_shortcut_resolution(
            1,
            "core.directory.copy".into(),
            Ok(BindingResolution {
                state: Arc::new(LauncherState {
                    session_id: 1,
                    revision: 0,
                    candidates: vec![candidate.clone()].into(),
                    ..Default::default()
                }),
                candidates: vec![candidate.clone()],
                requires_choice: true,
            }),
            cx,
        );
        assert!(view.shortcuts.resolving.is_none());
        assert_eq!(view.model.rows.len(), 1);
        assert_eq!(view.model.selection_id(), Some(candidate.id.as_str()));
        assert_eq!(
            view.notice.as_deref(),
            Some(l10n::choose_another_action(view.locale).as_str())
        );
    });
}

#[gpui_kit::test]
fn global_shortcut_activates_in_captured_mode_and_query_edit_releases_resolving(
    cx: &mut TestAppContext,
) {
    use anywhere_core::application::BindingResolution;
    use anywhere_protocol::LauncherState;

    let (window, view) = open_view(cx);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let binding = ActionShortcutBinding {
        action_id: "core.directory.copy".into(),
        title: "Copy Directory".into(),
        shortcut: "alt+KeyC".into(),
        global: true,
        routes: vec![crate::host::ActionShortcutRoute {
            action_id: "core.directory.copy".into(),
            title: "Copy Directory".into(),
            app_bundle_id: None,
            app_name: None,
            context_type: None,
        }],
    };
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(live.clone());
        view.runtime_state = RuntimeState::Ready;
        assert!(view.activate_action_shortcut(binding.clone(), window, cx));
        assert_eq!(view.input_mode, InputMode::CapturedEnvironment);
        let session_id = view.live_state.session_id.unwrap();
        view.apply_shared_state(
            Arc::new(LauncherState {
                session_id,
                revision: 0,
                ..Default::default()
            }),
            cx,
        );
        // Valid revision 0 snapshot must enter Core wait instead of staying pending.
        assert!(view.pending_shortcut_execution.is_none());
        assert_eq!(
            view.shortcuts.resolving.as_deref(),
            Some("core.directory.copy")
        );
    });
    // Typing while resolving cancels pending/resolving synchronously.
    cx.simulate_input(window, "hello");
    update_view_in_window(cx, window, &view, |view, cx, _| {
        let stale_gen = view.shortcuts.resolve_generation;
        assert!(view.shortcuts.resolving.is_none());
        assert!(view.pending_shortcut_execution.is_none());
        // A late callback from the superseded generation is ignored.
        view.apply_shortcut_resolution(
            stale_gen,
            "core.directory.copy".into(),
            Ok(BindingResolution {
                state: Arc::new(LauncherState::default()),
                candidates: Vec::new(),
                requires_choice: false,
            }),
            cx,
        );
        assert!(view.shortcuts.resolving.is_none());
    });
}

#[gpui_kit::test]
fn opening_settings_cancels_pending_and_inflight_shortcut_resolution_even_if_user_returns_to_launcher(
    cx: &mut TestAppContext,
) {
    use anywhere_core::application::BindingResolution;
    use anywhere_protocol::{Availability, CandidatePresentation, IconDescriptor, LauncherState};

    let (window, view) = open_view(cx);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    let binding = ActionShortcutBinding {
        action_id: "core.directory.copy".into(),
        title: "Copy Directory".into(),
        shortcut: "alt+KeyC".into(),
        global: true,
        routes: vec![crate::host::ActionShortcutRoute {
            action_id: "core.directory.copy".into(),
            title: "Copy Directory".into(),
            app_bundle_id: None,
            app_name: None,
            context_type: None,
        }],
    };
    let candidate = CandidatePresentation {
        id: "core.directory.copy:dir:1".into(),
        kind: CandidateKind::Action,
        is_menu: false,
        file_kind: None,
        title: "Copy Directory".into(),
        localized_titles: Default::default(),
        subtitle: Some("/tmp/alpha".into()),
        shortcut: None,
        icon: IconDescriptor {
            key: "folder".into(),
        },
        score: 100.0,
        group_id: "directory".into(),
        availability: Availability::enabled(),
        command_id: Some("core.directory.copy".into()),
        bundle_id: None,
        owning_app: None,
        menu_path: Vec::new(),
        context_keys: Vec::new(),
        execution_context_id: None,
        execution_target_label: None,
        primary_action: false,
        section_label: None,
    };

    // 1. Shortcut waiting for snapshot is cancelled when opening Settings, and a subsequent
    // snapshot does not start resolving it.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(live.clone());
        view.runtime_state = RuntimeState::Ready;
        assert!(view.activate_action_shortcut(binding.clone(), window, cx));
        assert!(view.pending_shortcut_execution.is_some());
        assert!(view.open_settings(window, cx));
        assert_eq!(view.screen, Screen::Settings);
        assert!(view.pending_shortcut_execution.is_none());
        let session_id = view.live_state.session_id.unwrap();
        view.apply_shared_state(
            Arc::new(LauncherState {
                session_id,
                revision: 0,
                ..Default::default()
            }),
            cx,
        );
        assert!(view.shortcuts.resolving.is_none());
    });

    // 2. In-flight shortcut resolution is cancelled when opening Settings; even after returning
    // to Launcher, the superseded callback is ignored and does not execute or show choices.
    let (stale_gen, session_id) = cx
        .update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.toggle_screen(window, cx);
                assert_eq!(view.screen, Screen::Launcher);
                assert!(view.activate_action_shortcut(binding.clone(), window, cx));
                let session_id = view.live_state.session_id.unwrap();
                view.apply_shared_state(
                    Arc::new(LauncherState {
                        session_id,
                        revision: 0,
                        ..Default::default()
                    }),
                    cx,
                );
                let stale_gen = view.shortcuts.resolve_generation;
                assert_eq!(
                    view.shortcuts.resolving.as_deref(),
                    Some("core.directory.copy")
                );
                assert!(view.open_settings(window, cx));
                assert!(view.shortcuts.resolving.is_none());
                assert_ne!(view.shortcuts.resolve_generation, stale_gen);
                view.toggle_screen(window, cx);
                assert_eq!(view.screen, Screen::Launcher);
                (stale_gen, session_id)
            })
        })
        .unwrap();

    update_view_in_window(cx, window, &view, |view, cx, _| {
        view.notice = None;
        view.apply_shortcut_resolution(
            stale_gen,
            "core.directory.copy".into(),
            Ok(BindingResolution {
                state: Arc::new(LauncherState {
                    session_id,
                    revision: 0,
                    candidates: vec![candidate.clone()].into(),
                    ..Default::default()
                }),
                candidates: vec![candidate],
                requires_choice: false,
            }),
            cx,
        );
        assert!(view.notice.is_none());
        assert!(view.shortcuts.resolving.is_none());
        assert!(view.model.rows.is_empty());
    });
}

#[gpui_kit::test]
fn hotkey_conflict_names_the_control_and_preserves_rollback_failures(cx: &mut TestAppContext) {
    let (_, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        view.locale = Locale::Zh;
        view.hotkey_error = Some("register Current App shortcut; previous bindings restored: HotKey already registered: HotKey { id: 123 }".into());
        assert_eq!(
            view.hotkey_error_message(),
            Some(l10n::shortcut_in_use(
                Locale::Zh,
                &l10n::current_app(Locale::Zh)
            ))
        );
        view.hotkey_error = Some(
            "register Current App shortcut; failed during rollback: HotKey already registered"
                .into(),
        );
        assert!(view
            .hotkey_error_message()
            .unwrap()
            .contains("failed during rollback"));
    });
}
