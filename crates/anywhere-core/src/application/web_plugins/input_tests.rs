use super::{tests::*, *};
use crate::core::context::{ContextSource, ContextValue, ResolvedContext};
use anywhere_protocol::{web_plugin::*, *};
use serde_json::json;

fn json_package() -> anywhere_plugin::web::VerifiedWebPackage {
    // Synthetic API 2 Web package coverage for the current inputMatchers protocol.
    // The built JSON example is exercised separately by web_sdk_conformance --json.
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/web-json-input-matchers.json")).unwrap();
    manifest.as_object_mut().unwrap().remove("entry");
    manifest["background"] = json!({"entry": "dist/background.js", "resolvers": []});
    for command in manifest["commands"].as_array_mut().unwrap() {
        command["runtime"] = json!("list");
        if let Some(entry) = command["entrypoint"].as_str() {
            let valid = entry.replace('-', "_");
            command["entrypoint"] = json!(valid);
        }
    }
    verified_package(
        manifest,
        &[(
            "dist/background.js",
            b"export function workspace() { return {}; } export function copyFormat() { return {}; }",
        )],
    )
}

fn raw(text: &str, source: ContextSource) -> ResolvedContext {
    ResolvedContext::new(TEXT, ContextValue::Text(text.into()), source, "test.input")
}

#[test]
fn context_only_web_commands_cannot_be_offered_or_executed_without_their_object() {
    let kind = "plugin.dev.example.tool.document";
    let package = package_manifest(
        json!({
            "schemaVersion":1, "id":"dev.example.tool", "name":"Example", "version":"1.0.0",
            "apiVersion":"2", "platforms":["macos"],
            "background":{"entry":"dist/background.js","resolvers":[]},
            "permissions":[{"name":"context.read", "types":[kind]}],
            "commands":[{"id":"open", "title":"Unescape", "entrypoint":"workspace",
                         "runtime":"background", "accepts":[kind], "requireContext":true}]
        }),
        "export function workspace() {}",
    );
    let (mut service, registry) = service(&package);
    let command = reference(&registry);
    let input = ResolvedContext::new(
        kind,
        ContextValue::Extension("{}".into()),
        ContextSource::UserInput,
        "test.extension",
    );
    assert!(offers(&registry, "Unescape", &[], None).is_empty());
    let found = offers(&registry, "", std::slice::from_ref(&input), None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].presentation.subtitle.as_deref(), Some("Example"));
    for context in [
        raw("Unescape", ContextSource::UserInput),
        ResolvedContext::new(
            crate::features::tools::ENTRY_CONTEXT,
            ContextValue::Text("".into()),
            ContextSource::ForegroundApplication,
            "core.launcher",
        ),
    ] {
        assert!(offers(&registry, "Unescape", std::slice::from_ref(&context), None).is_empty());
        assert!(service
            .start(
                &command,
                &context,
                context.session_id,
                context.revision,
                None,
                "",
            )
            .is_err());
    }
    start(&mut service, &command, &input);
}

#[test]
fn web_input_matchers_offer_typed_json_actions_and_keep_exact_invocation_text() {
    let package = json_package();
    let (mut service, registry) = service(&package);
    let text = " \n{\"n\":123456789012345678901,\"n\":1e9999,\"text\":\"中文\\n\"}\t";
    let input = raw(text, ContextSource::UserInput);
    let found = offers(&registry, text, std::slice::from_ref(&input), None);
    assert_eq!(found.len(), 4);
    assert!(!found
        .iter()
        .any(|offer| offer.presentation.title == "Unescape JSON"));
    let workspace = found
        .iter()
        .find(|offer| offer.presentation.title == "JSON Workspace")
        .unwrap();
    assert_eq!(workspace.context().unwrap().value.text(), text);
    let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
        .get("web:dev.anywhere.json-workspace:open")
        .unwrap()
        .executor
    else {
        panic!()
    };
    let id = start(&mut service, command, workspace.context().unwrap());
    let binding = service.bind(&id, WebPlatform::Macos).unwrap();
    assert_eq!(
        service
            .invocation(&binding, source(&binding))
            .unwrap()
            .input,
        WebInput::Text {
            source: ContextSource::UserInput,
            text: text.into()
        }
    );
    assert!(service
        .start(
            command,
            &raw("search term", ContextSource::UserInput),
            0,
            0,
            None,
            ""
        )
        .is_err());
    assert!(offers(&registry, text, &[input], Some("git")).is_empty());
}

#[test]
fn web_input_matchers_hide_unrecognized_text_while_keywords_open_an_empty_workspace() {
    let package = json_package();
    let (_, registry) = service(&package);
    for text in [
        "123",
        "true",
        "null",
        "\"text\"",
        "ordinary text",
        "{broken}",
        "[1,]",
    ] {
        assert!(offers(
            &registry,
            text,
            &[raw(text, ContextSource::UserInput)],
            None
        )
        .is_empty());
        assert!(offers(
            &registry,
            "",
            &[raw(text, ContextSource::SelectedText)],
            None
        )
        .is_empty());
    }
    for keyword in ["json", "JSON", "format", "格式化"] {
        let results = offers(
            &registry,
            keyword,
            &[raw(keyword, ContextSource::UserInput)],
            None,
        );
        assert!(results.is_empty(), "keyword: {keyword}");
    }
    let selected = raw("[]", ContextSource::SelectedText);
    assert_eq!(
        offers(&registry, "", std::slice::from_ref(&selected), None).len(),
        4
    );
    assert!(offers(&registry, "unrelated", &[selected], None).is_empty());
}

#[test]
fn web_input_matchers_require_matching_content_before_offering_helper_actions() {
    let (_, registry) = service(&json_package());
    for source in [ContextSource::SelectedText, ContextSource::Clipboard] {
        for text in ["ordinary text", "{broken}", "123"] {
            let input = raw(text, source);
            let results = offers(&registry, "json", std::slice::from_ref(&input), None);
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].presentation.title, "JSON Workspace");
            for keyword in ["copy", "minify", "escape", "unescape", "复制"] {
                assert!(offers(&registry, keyword, std::slice::from_ref(&input), None).is_empty());
            }
        }
        assert_eq!(offers(&registry, "", &[raw("[]", source)], None).len(), 4);
        let escaped = serde_json::to_string("[]").unwrap();
        assert_eq!(
            offers(&registry, "", &[raw(&escaped, source)], None).len(),
            5
        );
    }
    let facts = crate::core::session::facts::SessionFacts::default();
    let search = crate::core::search::engine::ActionSearch::new(
        &registry,
        &|_, _| Default::default(),
        &facts,
        1000,
        |_| 0,
    );
    let bindings = crate::features::tools::EntrySource { search: &search }.binding_offers(&[]);
    assert!(bindings.is_empty());
}

#[test]
fn web_input_matchers_reject_unmatched_execution_without_starting_a_webview() {
    let (mut service, registry) = service(&json_package());
    let workspace = ResolvedContext::new(
        crate::features::tools::ENTRY_CONTEXT,
        ContextValue::Text("".into()),
        ContextSource::ForegroundApplication,
        "core.launcher",
    );
    for id in ["copy-format", "copy-minify", "copy-escaped", "unescape"] {
        let action = registry
            .get(&format!("web:dev.anywhere.json-workspace:{id}"))
            .unwrap();
        let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &action.executor
        else {
            panic!("expected Web command");
        };
        for input in [
            workspace.clone(),
            raw("json", ContextSource::UserInput),
            raw("{broken}", ContextSource::SelectedText),
            raw("ordinary text", ContextSource::Clipboard),
        ] {
            assert!(
                service
                    .start(command, &input, input.session_id, input.revision, None, "",)
                    .is_err(),
                "{id}"
            );
        }
        if id == "unescape" {
            assert!(service
                .start(
                    command,
                    &raw("{}", ContextSource::SelectedText),
                    0,
                    0,
                    None,
                    ""
                )
                .is_err());
        }
    }
    assert!(service.invocations.is_empty());
}

fn capture(source: ContextSource, text: &str, age: u64) -> ContextCapturePresentation {
    ContextCapturePresentation {
        source,
        status: ContextCaptureStatus::Captured,
        captured_at_ms: 1000,
        clipboard_age_ms: Some(age),
        text: Some(text.into()),
    }
}

#[tokio::test]
async fn web_input_matchers_use_enabled_catalog_and_keep_selection_priority_and_clipboard_expiry() {
    let app = app();
    let package = json_package();
    let copied = capture(ContextSource::Clipboard, "{\"copied\":1}", 0);
    assert!(app
        .choose_activation_input(std::slice::from_ref(&copied), 1000, false, true, true)
        .is_none());
    app.publish_web_catalog(catalog(&package)).unwrap();
    assert!(app
        .choose_activation_input(std::slice::from_ref(&copied), 16000, false, true, true)
        .is_some());
    assert!(app
        .choose_activation_input(std::slice::from_ref(&copied), 16001, false, true, true)
        .is_none());
    let selected = capture(ContextSource::SelectedText, "[1,2]", 0);
    assert_eq!(
        app.choose_activation_input(&[selected, copied.clone()], 1000, true, true, false)
            .unwrap()
            .source,
        ContextSource::SelectedText
    );
    for text in ["ordinary text", "{broken", "123"] {
        let selected = capture(ContextSource::SelectedText, text, 0);
        assert_eq!(
            app.choose_activation_input(&[selected, copied.clone()], 1000, true, true, false)
                .unwrap()
                .source,
            ContextSource::Clipboard
        );
    }
    assert!(app.web_plugins.lock().unwrap().invocations.is_empty());
    app.publish_web_catalog(WebPluginCatalog::default())
        .unwrap();
    assert!(app
        .choose_activation_input(&[copied], 1000, false, true, true)
        .is_none());
}

#[test]
fn web_input_matcher_recognition_survives_persisted_toggle_and_reopen() {
    use crate::application::web_plugins::WebPackageStore;
    let temp = tempfile::tempdir().unwrap();
    let app = app();
    let package = json_package();
    let path = temp.path().join("json.awplugin");
    package
        .write_archive(std::fs::File::create(&path).unwrap())
        .unwrap();
    let root = temp.path().join("store");
    let mut store = WebPackageStore::open(root.clone(), WebPlatform::Macos, &app).unwrap();
    let review = store.inspect(&path).unwrap();
    store.approve(&app, &review.token).unwrap();
    assert!(app.resolver.base_registry().recognizes_web_input("{}"));
    store.set_enabled(&app, &review.id, false).unwrap();
    assert!(!app.resolver.base_registry().recognizes_web_input("{}"));
    drop(store);
    let mut store = WebPackageStore::open(root, WebPlatform::Macos, &app).unwrap();
    assert!(!app.resolver.base_registry().recognizes_web_input("{}"));
    store.set_enabled(&app, &review.id, true).unwrap();
    assert!(app.resolver.base_registry().recognizes_web_input("{}"));
    store.uninstall(&app, &review.id).unwrap();
    assert!(!app.resolver.base_registry().recognizes_web_input("{}"));
}

#[tokio::test]
async fn web_input_matcher_launcher_search_and_content_mode_execute_the_committed_candidate() {
    let app = app();
    app.publish_web_catalog(catalog(&json_package())).unwrap();
    let session = app.begin_activation().unwrap();
    let keyword = app
        .update_context_input(session, "JSON".into(), 1, None, InputMode::Search)
        .await
        .unwrap()
        .unwrap();
    let commands: Vec<_> = keyword
        .candidates
        .iter()
        .filter_map(|candidate| candidate.command_id.as_deref())
        .filter(|id| id.starts_with("web:dev.anywhere.json-workspace:"))
        .collect();
    assert!(commands.is_empty());
    for (revision, mode) in [(2, InputMode::Search), (3, InputMode::Content)] {
        let input = " {\"numbers\":[1,2,3]} ";
        let state = app
            .update_context_input(session, input.into(), revision, None, mode)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            state.candidates[0].command_id.as_deref(),
            Some("web:dev.anywhere.json-workspace:open"),
            "fresh JSON input should default to Workspace, not a copy helper"
        );
        let candidate = state
            .candidates
            .iter()
            .find(|candidate| {
                candidate.command_id.as_deref() == Some("web:dev.anywhere.json-workspace:open")
            })
            .expect("JSON Action must reach the real Launcher snapshot");
        let result = app
            .execute(session, revision, candidate.id.clone())
            .await
            .unwrap();
        assert!(result.succeeded(), "{:?}", result.error);
        let HostView::WebList { invocation_id } = result.view.unwrap() else {
            panic!()
        };
        let invocation = {
            let web = app.web_plugins.lock().unwrap();
            web.invocations.get(&invocation_id).unwrap().input.clone()
        };
        assert_eq!(
            invocation.input,
            WebInput::Text {
                source: ContextSource::UserInput,
                text: input.into(),
            }
        );
    }
}

#[tokio::test]
async fn web_escaped_input_matchers_keep_exact_invocation_and_route_each_entrypoint() {
    let app = app();
    app.publish_web_catalog(catalog(&json_package())).unwrap();
    let encoded = serde_json::to_string(r#"{"n":900719925474099312345,"s":"line\n"}"#).unwrap();
    let selected = capture(ContextSource::SelectedText, &encoded, 0);
    assert!(app
        .choose_activation_input(&[selected], 1000, true, true, false)
        .is_some());
    assert!(app.web_plugins.lock().unwrap().invocations.is_empty());
    let session = app.begin_activation().unwrap();
    for (index, command) in [
        "open",
        "copy-format",
        "copy-minify",
        "copy-escaped",
        "unescape",
    ]
    .into_iter()
    .enumerate()
    {
        let revision = index as u32 + 1;
        let state = app
            .update_context_input(session, encoded.clone(), revision, None, InputMode::Content)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(state.candidates.len(), 5);
        let command_id = format!("web:dev.anywhere.json-workspace:{command}");
        let candidate = state
            .candidates
            .iter()
            .find(|item| item.command_id.as_deref() == Some(command_id.as_str()))
            .unwrap();
        let result = app
            .execute(session, revision, candidate.id.clone())
            .await
            .unwrap();
        assert!(result.succeeded());
        let HostView::WebList { invocation_id } = result.view.unwrap() else {
            panic!()
        };
        let invocation = {
            let web = app.web_plugins.lock().unwrap();
            web.invocations.get(&invocation_id).unwrap().input.clone()
        };
        assert_eq!(
            invocation.entrypoint,
            if command == "open" {
                "workspace".to_owned()
            } else {
                command.replace('-', "_")
            }
        );
        assert_eq!(
            invocation.input,
            WebInput::Text {
                source: ContextSource::UserInput,
                text: encoded.clone()
            }
        );
    }
}
