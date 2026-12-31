use crate::support::*;

#[tokio::test]
async fn binding_waits_for_supplemental_capture_and_keeps_disabled_reason() {
    let dir = temp_dir();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    let gate = CaptureGate::new();
    let platform = Arc::new(TestPlatform {
        clipboard_gate: Mutex::new(Some(gate.clone())),
        no_git: true,
        ..TestPlatform::new(dir.path().canonicalize().unwrap(), true)
    });
    let app = app(platform.clone());
    let first = activate(&app).await;
    platform.clipboard_started.notified().await;
    let pending = app.resolve_action_binding(first.session_id, 0, "core.directory.copy");
    gate.release();
    assert!(pending.unwrap_err().to_string().contains("loading"));
    let _ = settled(&app, first.session_id, 0).await;
    assert_eq!(
        app.resolve_action_binding(first.session_id, 0, "core.directory.copy")
            .unwrap()
            .len(),
        1
    );
    assert!(app
        .resolve_action_binding(first.session_id, 0, "core.git.status")
        .unwrap_err()
        .to_string()
        .contains("Git 不可用"));
}

#[tokio::test]
async fn clipboard_shelf_binding_reaches_the_native_tool_without_context() {
    let app = app(Arc::new(TestPlatform::default()));
    let state = activate(&app).await;
    let _ = settled(&app, state.session_id, 0).await;
    let binding = app
        .wait_action_binding(state.session_id, 0, "core.clipboard.shelf")
        .await
        .unwrap();
    assert_eq!(binding.candidates.len(), 1);
    let output =
        execute_candidate(&app, state.session_id, 0, binding.candidates[0].id.clone()).await;
    assert!(matches!(
        output.view,
        Some(anywhere_protocol::HostView::NativeTool { ref id, .. })
            if id == "clipboard.shelf"
    ));
}

#[tokio::test]
async fn binding_resolves_current_business_action_outside_query_and_scope_and_records_usage() {
    let (_dir, root) = canonical_temp_dir();
    let platform = test_platform(root.clone(), true);
    let history = Arc::new(Mutex::new(MemoryUsage::default()));
    let app = Application::new(
        platform.clone(),
        registry(),
        Box::new(SharedHistory(history.clone())),
        vec![],
    );
    let session = activate(&app).await.session_id;
    let _ = settled(&app, session, 0).await;
    let queried = update_scoped(
        &app,
        session,
        "no matching action".into(),
        1,
        Some("git".into()),
    )
    .await;
    let state = settled(&app, session, queried.revision).await;
    assert!(state.candidates.is_empty());
    let actions = app
        .resolve_action_binding(session, 1, "core.directory.copy")
        .unwrap();
    assert_eq!(actions.len(), 1);
    assert!(execute_candidate(&app, session, 1, actions[0].id.clone())
        .await
        .succeeded());
    let expected_copy = anywhere_platform::paths::display_path(&root);
    assert!(platform
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(kind, value)| kind == "copy" && value == &expected_copy.to_string_lossy()));
    assert!(history
        .lock()
        .unwrap()
        .0
        .keys()
        .any(|(id, _, _)| id == "core.directory.copy"));
    app.deactivate(session).unwrap();
    assert!(app
        .resolve_action_binding(session, 1, "core.directory.copy")
        .is_err());
}

#[tokio::test]
async fn binding_does_not_guess_between_distinct_objects_or_reuse_old_context() {
    let platform = Arc::new(TestPlatform {
        clipboard: Mutex::new(Some("https://example.org/clipboard".into())),
        ..Default::default()
    });
    let app = Application::new(
        platform.clone(),
        registry(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let session = activate(&app).await.session_id;
    let _ = settled(&app, session, 0).await;
    let _ = try_update_input(&app, session, "https://example.org/input".into(), 1).await;
    let _ = settled(&app, session, 1).await;
    let choices = app
        .resolve_action_binding(session, 1, "core.url.open")
        .unwrap();
    assert_eq!(choices.len(), 2);
    assert_ne!(
        choices[0].execution_context_id,
        choices[1].execution_context_id
    );
    assert!(platform.calls.lock().unwrap().is_empty());
    // Copy of the clipboard URL is Hidden; only the distinct typed URL can be copied.
    assert_eq!(
        app.resolve_action_binding(session, 1, "core.url.copy")
            .unwrap()
            .len(),
        1
    );
    let _ = try_update_input(&app, session, "".into(), 2).await;
    let _ = settled(&app, session, 2).await;
    assert!(app
        .resolve_action_binding(session, 1, "core.url.open")
        .is_err());
    assert!(app
        .resolve_action_binding(session, 2, "core.url.copy")
        .is_err());
    app.replace_registry(ActionRegistry::default());
    assert!(app
        .resolve_action_binding(session, 2, "core.url.open")
        .is_err());
}

#[tokio::test]
async fn shortcut_catalog_expands_declared_scripts_without_context_or_row_ids() {
    let dir = temp_dir();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"scripts":{"check:types":"echo PRIVATE_BODY"}}"#,
    )
    .unwrap();
    let app = Application::new(
        test_platform(dir.path().canonicalize().unwrap(), true),
        registry(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let session = activate(&app).await.session_id;
    let _ = settled(&app, session, 0).await;
    let options = app.shortcut_actions().unwrap();
    let script = options
        .iter()
        .find(|a| a.title.contains("check:types"))
        .unwrap();
    assert!(script.action_id.starts_with("developer.node."));
    assert_eq!(script.context_types, vec![PROJECT_NODE]);
    assert!(options
        .iter()
        .all(|a| !a.action_id.contains(":catalog:") && !a.title.contains("PRIVATE_BODY")));
    assert!(app
        .resolve_action_binding(session, 0, "not.an.action")
        .is_err());
    app.deactivate(session).unwrap();
    assert!(app
        .shortcut_actions()
        .unwrap()
        .iter()
        .any(|a| a.action_id == script.action_id));
}

#[tokio::test]
async fn global_binding_waits_for_new_capture_and_can_be_cancelled() {
    let dir = temp_dir();
    let gate = CaptureGate::new();
    let platform = Arc::new(TestPlatform {
        clipboard_gate: Mutex::new(Some(gate.clone())),
        ..TestPlatform::new(dir.path().canonicalize().unwrap(), true)
    });
    let app = Arc::new(app(platform.clone()));
    let first = activate(&app).await;
    platform.clipboard_started.notified().await;
    let session_id = first.session_id;
    let pending = tokio::spawn({
        let app = app.clone();
        async move {
            app.wait_action_binding(session_id, 0, "core.directory.copy")
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(!pending.is_finished());
    app.deactivate(first.session_id).unwrap();
    assert!(pending
        .await
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("expired"));
    gate.release();
    let second = activate(&app).await;
    assert_ne!(second.session_id, first.session_id);
    let result = app
        .wait_action_binding(second.session_id, 0, "core.directory.copy")
        .await
        .unwrap();
    assert_eq!(result.state.session_id, second.session_id);
    assert!(result.state.context_complete);
    assert_eq!(result.candidates.len(), 1);
    assert!(platform.calls.lock().unwrap().is_empty()); // Resolution has no side effects.
    assert!(app
        .wait_action_binding(first.session_id, 0, "core.directory.copy")
        .await
        .is_err());
}

#[tokio::test]
async fn global_binding_times_out_without_executing_when_permission_read_is_blocked() {
    let gate = CaptureGate::new();
    let platform = Arc::new(TestPlatform {
        clipboard_gate: Mutex::new(Some(gate.clone())),
        ..Default::default()
    });
    let app = app(platform.clone());
    let state = activate(&app).await;
    platform.clipboard_started.notified().await;
    let result = app
        .wait_action_binding(state.session_id, 0, "core.url.open")
        .await;
    gate.release();
    assert!(result.unwrap_err().to_string().contains("timed out"));
    assert!(platform.calls.lock().unwrap().is_empty());
    app.deactivate(state.session_id).unwrap();
}

fn route(
    action: &str,
    app: Option<&str>,
    context: Option<&str>,
) -> anywhere_core::application::ShortcutRoute {
    anywhere_core::application::ShortcutRoute {
        action_id: action.into(),
        app_bundle_id: app.map(Into::into),
        context_type: context.map(Into::into),
    }
}

#[tokio::test]
async fn intent_matches_captured_app_and_context_before_availability_outside_scope() {
    let dir = temp_dir();
    let platform = test_platform(dir.path().canonicalize().unwrap(), true);
    let app = app(platform.clone());
    let first = activate(&app).await;
    let _ = settled(&app, first.session_id, 0).await;
    let _ = try_update_scoped(
        &app,
        first.session_id,
        "https://example.org/current".into(),
        1,
        Some("git".into()),
    )
    .await;
    let _ = settled(&app, first.session_id, 1).await;
    let rules = [
        route("core.directory.copy", None, None),
        route("core.directory.copy", None, Some(DIRECTORY)),
        route("core.url.open", Some("com.apple.finder"), Some(URL)),
    ];
    let chosen = app
        .resolve_shortcut_intent(first.session_id, 1, &rules)
        .unwrap();
    assert!(!chosen.requires_choice);
    assert_eq!(chosen.candidates.len(), 1);
    assert_eq!(
        chosen.candidates[0].command_id.as_deref(),
        Some("core.url.open")
    );
    assert!(platform.calls.lock().unwrap().is_empty());
    assert!(
        execute_candidate(&app, first.session_id, 1, chosen.candidates[0].id.clone())
            .await
            .succeeded()
    );
    assert!(platform
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(op, value)| op == "url" && value == "https://example.org/current"));
    assert!(app
        .shortcut_applications()
        .unwrap()
        .iter()
        .any(|a| a.bundle_id == "com.apple.finder" && a.title == "Finder"));
}

#[tokio::test]
async fn intent_equal_specificity_forces_choice_even_after_deduplicating_same_target() {
    let dir = temp_dir();
    let app = app(Arc::new(TestPlatform::new(
        dir.path().canonicalize().unwrap(),
        true,
    )));
    let state = activate(&app).await;
    let _ = settled(&app, state.session_id, 0).await;
    let rules = [
        route("core.directory.copy", Some("com.apple.finder"), None),
        route("core.directory.copy", None, Some(DIRECTORY)),
    ];
    let result = app
        .resolve_shortcut_intent(state.session_id, 0, &rules)
        .unwrap();
    assert!(result.requires_choice);
    assert_eq!(result.candidates.len(), 1); // No automatic execution even for the same target.
    let different = [
        route("core.directory.copy", Some("com.apple.finder"), None),
        route("core.directory.terminal", None, Some(DIRECTORY)),
    ];
    let result = app
        .resolve_shortcut_intent(state.session_id, 0, &different)
        .unwrap();
    assert!(result.requires_choice);
    assert_eq!(result.candidates.len(), 2);
}

#[tokio::test]
async fn intent_unavailable_specific_action_never_uses_fallback_or_wrong_context_target() {
    let dir = temp_dir();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    let platform = Arc::new(TestPlatform {
        no_git: true,
        ..TestPlatform::new(dir.path().canonicalize().unwrap(), true)
    });
    let app = app(platform.clone());
    let state = activate(&app).await;
    let _ = settled(&app, state.session_id, 0).await;
    let rules = [
        route("core.directory.copy", None, None),
        route(
            "core.git.status",
            Some("com.apple.finder"),
            Some(GIT_REPOSITORY),
        ),
    ];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &rules)
        .unwrap_err()
        .to_string()
        .contains("Git 不可用"));
    let wrong_type = [
        route("core.directory.copy", None, None),
        route(
            "core.directory.copy",
            Some("com.apple.finder"),
            Some(GIT_REPOSITORY),
        ),
    ];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &wrong_type)
        .unwrap_err()
        .to_string()
        .contains("required context type"));
    assert!(platform.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn intent_rejects_no_match_duplicate_predicates_bad_input_and_stale_catalog() {
    let dir = temp_dir();
    let app = app(Arc::new(TestPlatform::new(
        dir.path().canonicalize().unwrap(),
        true,
    )));
    let state = activate(&app).await;
    let _ = settled(&app, state.session_id, 0).await;
    let nomatch = [route("core.directory.copy", Some("com.apple.safari"), None)];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &nomatch)
        .unwrap_err()
        .to_string()
        .contains("No shortcut rule"));
    let duplicate = [
        route("core.directory.copy", None, None),
        route("core.directory.terminal", None, None),
    ];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &duplicate)
        .unwrap_err()
        .to_string()
        .contains("distinct"));
    let malformed = [route(
        "core.directory.copy",
        None,
        Some("core.directory/../../"),
    )];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &malformed)
        .is_err());
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &[])
        .is_err());
    let rules = [route("core.directory.copy", None, None)];
    let resolved = app
        .wait_shortcut_intent(state.session_id, 0, &rules)
        .await
        .unwrap();
    assert_eq!(resolved.candidates.len(), 1);
    app.replace_registry(ActionRegistry::default());
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &rules)
        .is_err());
    assert!(app
        .execute(state.session_id, 0, resolved.candidates[0].id.clone())
        .await
        .is_err());
}

#[tokio::test]
async fn shortcut_waits_for_finder_selection_capture_and_requires_choice() {
    let dir_a = temp_dir();
    let dir_b = temp_dir();
    let path_a = dir_a.path().canonicalize().unwrap();
    let path_b = dir_b.path().canonicalize().unwrap();
    let gate = CaptureGate::new();
    let platform = Arc::new(TestPlatform {
        selected_paths: Mutex::new(vec![path_b.clone()]),
        selection_gate: Mutex::new(Some(gate.clone())),
        ..TestPlatform::new(path_a.clone(), true)
    });
    let app = Arc::new(app(platform.clone()));
    let state = activate(&app).await;
    platform.selection_started.notified().await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !app.supplemental_ready(state.session_id) {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let rules = [route("core.directory.copy", None, None)];
    assert!(app
        .resolve_shortcut_intent(state.session_id, 0, &rules)
        .unwrap_err()
        .to_string()
        .contains("loading"));

    let waiter = {
        let app = app.clone();
        let rules = rules.to_vec();
        tokio::spawn(async move { app.wait_shortcut_intent(state.session_id, 0, &rules).await })
    };
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(
        !waiter.is_finished(),
        "shortcut resolved before Finder selection published"
    );

    gate.release();
    let resolved = waiter.await.unwrap().unwrap();
    assert!(resolved.candidates.len() >= 2);
}

#[tokio::test]
async fn registration_catalog_distinguishes_revocation_from_missing_project() {
    let app = Application::new(
        Arc::new(TestPlatform::default()),
        registry(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let script = "developer.node.pnpm.script.636865636b3a7479706573";
    let cargo = "developer.cargo.run.61707000617070";
    let ids = vec![
        "core.directory.copy",
        script,
        cargo,
        "removed.plugin.action",
        "developer.node.pnpm.script.00",
        "developer.cargo.run.00",
        "developer.node.pnpm.script.636865636B",
        "menu:untrusted",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    let supported = app.supported_shortcut_actions(&ids).unwrap();
    assert_eq!(supported, vec!["core.directory.copy", cargo, script]);
    // No node/rust Context exists: the installed factory still supports future capture.
    assert!(!app
        .shortcut_actions()
        .unwrap()
        .iter()
        .any(|a| a.action_id == script));
    app.replace_registry(ActionRegistry::default());
    assert!(app.supported_shortcut_actions(&ids).unwrap().is_empty());
    app.replace_registry(registry());
    assert_eq!(app.supported_shortcut_actions(&ids).unwrap(), supported);
    assert!(app
        .supported_shortcut_actions(&vec!["x".into(); 2049])
        .is_err());
}

#[tokio::test]
async fn plugin_binding_registration_tracks_catalog_replacement_without_context() {
    use anywhere_core::core::action::{
        availability::AvailabilityRule,
        bundle::ActionSpec,
        handler::{ActionHandler, ExecutionOutput},
    };
    struct WrapStatus;
    impl ActionHandler for WrapStatus {
        fn execute(&self, _: &ResolvedContext, _: &dyn Platform) -> Result<ExecutionOutput> {
            Ok(ExecutionOutput::dismiss())
        }
    }
    let mut installed = registry();
    installed
        .register(
            ActionSpec {
                localized_titles: &[],
                id: "wrap.status",
                title: "Wrapped Git Status",
                accepts: GIT_REPOSITORY,
                handler: &WrapStatus,
                availability: AvailabilityRule::Enabled,
                base_priority: 0,
                icon: "bolt",
                aliases: &[],
                keywords: &[],
                primary_action: false,
            }
            .descriptor("git"),
        )
        .unwrap();
    let app = Application::new(
        Arc::new(TestPlatform::default()),
        installed.clone(),
        Box::<MemoryUsage>::default(),
        vec![],
    );
    let ids = vec!["wrap.status".into()];
    assert_eq!(app.supported_shortcut_actions(&ids).unwrap(), ids);
    app.replace_registry(registry());
    assert!(app.supported_shortcut_actions(&ids).unwrap().is_empty());
    app.replace_registry(installed);
    assert_eq!(app.supported_shortcut_actions(&ids).unwrap(), ids);
}

#[tokio::test]
async fn shortcut_waits_for_blocked_directory_after_early_selection_release() {
    let dir_a = temp_dir();
    let dir_b = temp_dir();
    let path_a = dir_a.path().canonicalize().unwrap();
    let path_b = dir_b.path().canonicalize().unwrap();
    let sel_gate = CaptureGate::new();
    let platform = Arc::new(TestPlatform {
        selected_paths: Mutex::new(vec![path_b.clone()]),
        selection_gate: Mutex::new(Some(sel_gate.clone())),
        ..TestPlatform::new(path_a.clone(), true)
    });
    let dir_gate = platform.push_gate();
    let app = Arc::new(app(platform.clone()));
    let state = activate(&app).await;
    assert!(!state.context_complete);
    platform.directory_started.notified().await;
    platform.selection_started.notified().await;

    let rules = [route("core.directory.copy", None, None)];
    let waiter = {
        let app = app.clone();
        let rules = rules.to_vec();
        tokio::spawn(async move { app.wait_shortcut_intent(state.session_id, 0, &rules).await })
    };

    // Release Finder selection B while Current Directory A is still blocked.
    sel_gate.release();
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(
        !waiter.is_finished(),
        "shortcut resolved prematurely when Finder selection finished before Current Directory"
    );
    assert!(platform.calls.lock().unwrap().is_empty());

    dir_gate.release();
    let resolved = waiter.await.unwrap().unwrap();
    assert!(resolved.state.context_complete);
    assert_eq!(resolved.candidates.len(), 2);
    assert!(platform.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn shortcut_prohibits_auto_execution_when_selection_or_directory_times_out() {
    let (_dir_a, path_a) = canonical_temp_dir();
    let platform = Arc::new(TestPlatform {
        selection_error: Mutex::new(Some(anywhere_platform::ContextReadError::TimedOut)),
        ..TestPlatform::new(path_a.clone(), true)
    });
    let launcher = app(platform.clone());
    let state = activate(&launcher).await;
    let rules = [route("core.directory.copy", None, None)];
    let resolved = launcher
        .wait_shortcut_intent(state.session_id, 0, &rules)
        .await
        .unwrap();
    assert!(resolved.requires_choice);
    assert_eq!(resolved.candidates.len(), 1);
    assert!(platform.calls.lock().unwrap().is_empty());

    // Empty + TimedOut fails closed with timeout and zero side effects.
    let no_dir_platform = Arc::new(TestPlatform {
        finder: false,
        frontmost_bundle: Some("com.apple.finder"),
        directory_error: Mutex::new(Some(anywhere_platform::ContextReadError::TimedOut)),
        selection_error: Mutex::new(Some(anywhere_platform::ContextReadError::TimedOut)),
        ..Default::default()
    });
    let launcher2 = app(no_dir_platform.clone());
    let state2 = activate(&launcher2).await;
    let err = launcher2
        .wait_shortcut_intent(state2.session_id, 0, &rules)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("timed out"));
    assert!(no_dir_platform.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn shortcut_cancellation_and_session_replacement_have_zero_side_effects() {
    let dir = temp_dir();
    let platform = test_platform(dir.path().canonicalize().unwrap(), true);
    let dir_gate = platform.push_gate();
    let app = Arc::new(app(platform.clone()));
    assert_eq!(
        app.shortcut_input_mode(
            "core.directory.copy",
            &[route("core.directory.copy", None, None)]
        ),
        InputMode::CapturedEnvironment
    );
    assert_eq!(
        app.shortcut_input_mode("core.clipboard.shelf", &[]),
        InputMode::Search
    );

    let first = activate(&app).await;
    let first_id = first.session_id;
    let rules = [route("core.directory.copy", None, None)];
    let waiter = {
        let app = app.clone();
        let rules = rules.to_vec();
        tokio::spawn(async move { app.wait_shortcut_intent(first_id, 0, &rules).await })
    };
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(!waiter.is_finished());

    // Replacing the session expires the old shortcut wait without executing anything.
    let second_id = app.begin_activation().unwrap();
    assert_ne!(second_id, first_id);
    dir_gate.release();
    assert!(waiter
        .await
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("expired"));
    assert!(platform.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn shortcut_prohibits_auto_execution_of_fallback_rule_when_higher_priority_source_times_out()
{
    let platform = Arc::new(TestPlatform {
        finder: false,
        frontmost_bundle: Some("com.apple.finder"),
        directory_error: Mutex::new(Some(anywhere_platform::ContextReadError::TimedOut)),
        clipboard: Mutex::new(Some("https://example.org/fallback".into())),
        ..Default::default()
    });
    let launcher = app(platform.clone());
    let state = activate(&launcher).await;
    let rules = [
        route("core.directory.copy", None, Some(DIRECTORY)),
        route("core.url.open", None, None),
    ];
    let resolved = launcher
        .wait_shortcut_intent(state.session_id, 0, &rules)
        .await
        .unwrap();
    assert!(resolved.requires_choice);
    assert_eq!(resolved.candidates.len(), 1);
    assert_eq!(
        resolved.candidates[0].command_id.as_deref(),
        Some("core.url.open")
    );
    assert!(platform.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn shortcut_prohibits_auto_execution_on_non_timeout_capture_failure_and_unsupported_stays_allowed(
) {
    let (_dir_a, path_a) = canonical_temp_dir();
    for error in [
        anywhere_platform::ContextReadError::TooManyItems,
        anywhere_platform::ContextReadError::PermissionDenied,
    ] {
        let platform = Arc::new(TestPlatform {
            selection_error: Mutex::new(Some(error)),
            ..TestPlatform::new(path_a.clone(), true)
        });
        let launcher = app(platform.clone());
        let state = activate(&launcher).await;
        let rules = [route("core.directory.copy", None, None)];
        let resolved = launcher
            .wait_shortcut_intent(state.session_id, 0, &rules)
            .await
            .unwrap();
        assert!(resolved.requires_choice, "{error:?}");
        assert_eq!(resolved.candidates.len(), 1);
        assert!(platform.calls.lock().unwrap().is_empty());
    }

    // Unsupported on an unrelated control capability (e.g., AXSelectedText in Finder)
    // must not block auto-execution of an unambiguous clipboard URL rule.
    let platform = Arc::new(TestPlatform {
        finder: false,
        frontmost_bundle: Some("com.apple.finder"),
        clipboard: Mutex::new(Some("https://example.org/ok".into())),
        selected_text_error: Mutex::new(Some(anywhere_platform::ContextReadError::Unsupported)),
        ..Default::default()
    });
    let launcher = app(platform.clone());
    let state = activate(&launcher).await;
    let rules = [route("core.url.open", None, None)];
    let resolved = launcher
        .wait_shortcut_intent(state.session_id, 0, &rules)
        .await
        .unwrap();
    assert!(!resolved.requires_choice);
    assert_eq!(resolved.candidates.len(), 1);
}

#[tokio::test]
async fn shortcut_prohibits_auto_execution_when_finder_expansion_is_truncated() {
    let dir_a = temp_dir();
    let dir_b = temp_dir();
    let path_a = dir_a.path().canonicalize().unwrap();
    let path_b = dir_b.path().canonicalize().unwrap();

    let mut selected = Vec::new();
    for i in 0..8 {
        let file = path_a.join(format!("file-{i}.txt"));
        std::fs::write(&file, "x").unwrap();
        selected.push(file);
    }
    selected.push(path_b);

    let platform = Arc::new(TestPlatform {
        selected_paths: Mutex::new(selected),
        ..TestPlatform::new(path_a, true)
    });
    let launcher = app(platform.clone());
    let state = activate(&launcher).await;

    // Directory rule must not auto-execute Current Directory A because item 9 (dir B) was truncated.
    let dir_rules = [route("core.directory.copy", None, None)];
    let resolved = launcher
        .wait_shortcut_intent(state.session_id, 0, &dir_rules)
        .await
        .unwrap();
    assert!(resolved.requires_choice);
    assert_eq!(resolved.candidates.len(), 1);
    assert!(platform.calls.lock().unwrap().is_empty());

    // File selection holds all 9 paths untruncated, so file_selection actions remain unambiguous.
    let selection_rules = [route("core.file_selection.copy_paths", None, None)];
    let resolved_selection = launcher
        .wait_shortcut_intent(state.session_id, 0, &selection_rules)
        .await
        .unwrap();
    assert!(!resolved_selection.requires_choice);
    assert_eq!(resolved_selection.candidates.len(), 1);
}

#[tokio::test]
async fn shortcut_prohibits_auto_execution_when_frontmost_application_capture_fails() {
    for (error, expected_phrase) in [
        (
            anywhere_platform::ContextReadError::Unavailable,
            "failed or was incomplete",
        ),
        (anywhere_platform::ContextReadError::TimedOut, "timed out"),
    ] {
        // App-specific rule + generic fallback rule: frontmost capture failure must require
        // confirmation rather than silently executing the fallback rule.
        let platform = Arc::new(TestPlatform {
            frontmost_error: Mutex::new(Some(error)),
            clipboard: Mutex::new(Some("https://example.org/fallback".into())),
            ..Default::default()
        });
        let launcher = app(platform.clone());
        let state = activate(&launcher).await;
        let rules = [
            route("core.clipboard.shelf", Some("com.apple.Safari"), None),
            route("core.url.open", None, None),
        ];
        let resolved = launcher
            .wait_shortcut_intent(state.session_id, 0, &rules)
            .await
            .unwrap();
        assert!(resolved.requires_choice, "{error:?}");
        assert_eq!(resolved.candidates.len(), 1);
        assert_eq!(
            resolved.candidates[0].command_id.as_deref(),
            Some("core.url.open")
        );
        assert!(platform.calls.lock().unwrap().is_empty());

        // App-specific-only rule must surface the capture failure instead of "no matching rule".
        let app_only = [route("core.url.open", Some("com.apple.Safari"), None)];
        let err = launcher
            .wait_shortcut_intent(state.session_id, 0, &app_only)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(expected_phrase), "{error:?}: {err}");

        // Context-specific rule + generic fallback rule: frontmost failure skips Directory/Finder
        // capture, so the generic fallback must also require confirmation.
        let context_rules = [
            route("core.directory.copy", None, Some(DIRECTORY)),
            route("core.url.open", None, None),
        ];
        let resolved_ctx = launcher
            .wait_shortcut_intent(state.session_id, 0, &context_rules)
            .await
            .unwrap();
        assert!(resolved_ctx.requires_choice, "{error:?}");
        assert!(platform.calls.lock().unwrap().is_empty());
    }
}
