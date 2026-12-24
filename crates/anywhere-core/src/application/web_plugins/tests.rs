use super::*;
use crate::features::tools::ENTRY_CONTEXT;
use crate::{
    application::Application,
    core::{
        action::descriptor::{ActionExecutor, ActionRegistry},
        context::{ContextSource, ContextValue, ResolvedContext},
        ranking::usage::MemoryUsage,
        search::{candidate::Candidate, engine::ActionSearch, query::Query},
        session::facts::SessionFacts,
    },
};
use anywhere_plugin::web::VerifiedWebPackage;
use anywhere_protocol::{web_plugin::*, *};
use std::{
    io::{Cursor, Write},
    sync::Arc,
    time::Duration,
};
use zip::{write::SimpleFileOptions, ZipWriter};

#[test]
fn storage_namespace_preserves_existing_keys_after_digest_upgrade() {
    assert_eq!(
        storage_namespace("example.plugin", "example.resolver"),
        "web.c04bdad9625b0272b5b9a40cb17db1a36d460849b88ae0d5b31245cd4d6e1277"
    );
    assert_ne!(storage_namespace("ab", "c"), storage_namespace("a", "bc"));
}

pub(super) fn package(
    permissions: serde_json::Value,
    accepts: serde_json::Value,
    body: &str,
) -> VerifiedWebPackage {
    package_named("dev.example.tool", permissions, accepts, body)
}
pub(super) fn package_named(
    id: &str,
    permissions: serde_json::Value,
    accepts: serde_json::Value,
    body: &str,
) -> VerifiedWebPackage {
    let manifest = serde_json::json!({"schemaVersion":1,"id":id,"name":"Example","version":"1.0.0","apiVersion":"2","platforms":["macos"],"entry":"index.html","permissions":permissions,"commands":[{"id":"open","title":"Text Pad","keywords":["scratchpad"],"accepts":accepts,"entrypoint":"workspace"}]});
    package_manifest(manifest, body)
}
pub(super) fn package_manifest(manifest: serde_json::Value, body: &str) -> VerifiedWebPackage {
    verified_package(manifest, &[("index.html", body.as_bytes())])
}
pub(super) fn verified_package(
    manifest: serde_json::Value,
    assets: &[(&str, &[u8])],
) -> VerifiedWebPackage {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in std::iter::once(("manifest.json", serde_json::to_vec(&manifest).unwrap()))
        .chain(assets.iter().map(|(name, bytes)| (*name, bytes.to_vec())))
    {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    VerifiedWebPackage::read(Cursor::new(zip.finish().unwrap().into_inner())).unwrap()
}

pub(super) fn approval(package: &VerifiedWebPackage) -> WebPackageApproval {
    WebPackageApproval {
        plugin_id: package.manifest().id.clone(),
        content_digest: package.digest().into(),
        permissions: package.manifest().permissions.clone(),
        source_id: "local:user-picked-package".into(),
    }
}
pub(super) fn catalog(package: &VerifiedWebPackage) -> WebPluginCatalog {
    WebPluginCatalog::prepare(WebPlatform::Macos, [(package, approval(package))]).unwrap()
}
pub(super) fn app() -> Application {
    Application::new(
        Arc::new(crate::application::source_catalog_tests::QuietPlatform),
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        vec![],
    )
}
pub(super) fn source(binding: &WebDocumentBinding) -> WebMessageSource<'_> {
    WebMessageSource {
        runtime_id: binding.runtime_id(),
        document_epoch: binding.document_epoch(),
        origin: binding.origin(),
        main_frame: true,
    }
}
pub(super) fn context(value: &str) -> ResolvedContext {
    ResolvedContext::new(
        TEXT,
        ContextValue::Text(value.into()),
        ContextSource::SelectedText,
        "test",
    )
}
pub(super) fn offers(
    registry: &ActionRegistry,
    input: &str,
    contexts: &[ResolvedContext],
    scope: Option<&str>,
) -> Vec<Candidate> {
    let facts = SessionFacts::default();
    let search = ActionSearch::new(registry, &|_, _| Default::default(), &facts, 1000, |_| 0);
    let entries = crate::features::tools::EntrySource { search: &search };
    search
        .search_scoped(&Query::parse(input), contexts, &[&entries], scope)
        .candidates
}
pub(super) fn reference(
    registry: &ActionRegistry,
) -> crate::core::action::web_command::WebCommandRef {
    let action = registry.get("web:dev.example.tool:open").unwrap();
    let ActionExecutor::WebCommand(command) = &action.executor else {
        panic!("wrong executor");
    };
    command.clone()
}
pub(super) fn start_broker(
    broker: &WebPluginBroker,
    command: &crate::core::action::web_command::WebCommandRef,
    input: &ResolvedContext,
) -> String {
    let HostView::WebPlugin { invocation_id } = broker
        .start(
            command,
            input,
            input.session_id,
            input.revision,
            None,
            "test.app",
        )
        .unwrap()
    else {
        panic!("wrong view");
    };
    invocation_id
}

pub(super) fn start(
    service: &mut WebPluginService,
    command: &crate::core::action::web_command::WebCommandRef,
    input: &ResolvedContext,
) -> String {
    let HostView::WebPlugin { invocation_id } = service
        .start(
            command,
            input,
            input.session_id,
            input.revision,
            None,
            "test.app",
        )
        .unwrap()
    else {
        panic!("wrong view");
    };
    invocation_id
}
pub(super) fn service(package: &VerifiedWebPackage) -> (WebPluginService, ActionRegistry) {
    let catalog = catalog(package);
    let registry = catalog.append_to(&ActionRegistry::default(), true).unwrap();
    let mut service = WebPluginService::default();
    service.replace_catalog(catalog);
    (service, registry)
}

#[test]
fn catalog_requires_exact_review_and_platform_and_rejects_duplicate_ids() {
    let package = package(serde_json::json!([]), serde_json::json!([]), "hello");
    for which in 0..4 {
        let mut review = approval(&package);
        match which {
            0 => review.content_digest = "old".into(),
            1 => review.permissions.push(WebPermission::CurrentApp {}),
            2 => review.plugin_id = "dev.other".into(),
            _ => review.source_id.clear(),
        }
        assert!(WebPluginCatalog::prepare(WebPlatform::Macos, [(&package, review)]).is_err());
    }
    assert!(
        WebPluginCatalog::prepare(WebPlatform::Windows, [(&package, approval(&package))]).is_err()
    );
    assert!(WebPluginCatalog::prepare(
        WebPlatform::Macos,
        [
            (&package, approval(&package)),
            (&package, approval(&package))
        ]
    )
    .is_err());
}

#[test]
fn windows_bind_keeps_the_custom_protocol_origin_used_by_the_host() {
    let manifest = serde_json::json!({"schemaVersion":1,"id":"dev.example.tool","name":"Example","version":"1.0.0","apiVersion":"2","platforms":["windows"],"entry":"index.html","permissions":[{"name":"context.read","types":[TEXT]}],"commands":[{"id":"open","title":"Text Pad","keywords":["scratchpad"],"accepts":[TEXT],"entrypoint":"workspace"}]});
    let package = package_manifest(manifest, "hello");
    let catalog =
        WebPluginCatalog::prepare(WebPlatform::Windows, [(&package, approval(&package))]).unwrap();
    let registry = catalog.append_to(&ActionRegistry::default(), true).unwrap();
    let mut service = WebPluginService::default();
    service.replace_catalog(catalog);
    let input = context("document");
    let invocation = start(&mut service, &reference(&registry), &input);
    let binding = service.bind(&invocation, WebPlatform::Windows).unwrap();

    assert!(binding.origin().starts_with("anywhere-plugin://"));
    assert!(binding.origin().ends_with(".plugin.local"));
}

#[test]
fn normal_search_never_exports_keywords_or_unmatched_text_fallbacks() {
    let package = package(
        serde_json::json!([{"name":"context.read","types":[TEXT]}]),
        serde_json::json!([TEXT]),
        "hello",
    );
    let (mut service, registry) = service(&package);
    let raw = ResolvedContext::new(
        TEXT,
        ContextValue::Text("scratchpad".into()),
        ContextSource::UserInput,
        "core.input",
    );
    assert!(offers(&registry, "unrelated", std::slice::from_ref(&raw), None).is_empty());
    let global = offers(&registry, "scratchpad", &[raw], None);
    assert_eq!(global.len(), 1);
    assert_eq!(global[0].context().unwrap().type_id, ENTRY_CONTEXT);
    assert_eq!(
        registry
            .persistent_binding("web:dev.example.tool:open")
            .unwrap()
            .action_id
            .as_str(),
        "web:dev.example.tool:open"
    );
    let id = start(
        &mut service,
        &reference(&registry),
        global[0].context().unwrap(),
    );
    let binding = service.bind(&id, WebPlatform::Macos).unwrap();
    assert_eq!(
        service
            .invocation(&binding, source(&binding))
            .unwrap()
            .input,
        WebInput::Empty {
            reason: WebInputReason::NoObject
        }
    );
    let selected = offers(&registry, "Text Pad", &[context("actual selection")], None);
    assert_eq!(selected.len(), 1);
    assert_eq!(
        selected[0].context().unwrap().value.text(),
        "actual selection"
    );
    assert!(offers(&registry, "Text Pad", &[], Some("git")).is_empty());
}

#[test]
fn context_projection_is_permission_scoped_and_does_not_leak_paths_or_properties() {
    let input = context("secret");
    assert_eq!(
        projection::build_with_resources(&input, &[]).unwrap().0,
        WebInput::Empty {
            reason: WebInputReason::PermissionDenied
        }
    );
    let grant = [WebPermission::ContextRead {
        types: vec![TEXT.into(), DIRECTORY.into(), FILE_SELECTION.into()],
    }];
    assert_eq!(
        projection::build_with_resources(&input, &grant).unwrap().0,
        WebInput::Text {
            source: ContextSource::SelectedText,
            text: "secret".into()
        }
    );
    let large = context(&"x".repeat(anywhere_protocol::web_bridge::MAX_TEXT_BYTES + 1));
    assert_eq!(
        projection::build_with_resources(&large, &grant).unwrap().0,
        WebInput::Empty {
            reason: WebInputReason::TooLarge
        }
    );
    let directory = ResolvedContext::new(
        DIRECTORY,
        ContextValue::Directory("/private/project/repo".into()),
        ContextSource::FinderSelection,
        "test",
    );
    let (input, handles) = projection::build_with_resources(&directory, &grant).unwrap();
    let json = serde_json::to_string(&input).unwrap();
    assert!(!json.contains("/private"));
    let WebInput::Resources { items, .. } = input else {
        panic!("no resource");
    };
    assert_eq!(items[0].name, "repo");
    assert!(handles.is_none());
    assert!(!items[0].readable);
    let selection = ResolvedContext::new(
        FILE_SELECTION,
        ContextValue::FileSelection(vec!["/a".into(); 129].into()),
        ContextSource::FinderSelection,
        "test",
    );
    assert_eq!(
        projection::build_with_resources(&selection, &grant)
            .unwrap()
            .0,
        WebInput::Empty {
            reason: WebInputReason::TooLarge
        }
    );
    let mut invalid = directory;
    invalid.value = ContextValue::Extension("must not coerce to a path".into());
    assert_eq!(
        projection::build_with_resources(&invalid, &grant)
            .unwrap()
            .0,
        WebInput::Empty {
            reason: WebInputReason::UnsupportedType
        }
    );
}

#[test]
fn source_frame_runtime_epoch_and_reload_are_qualified() {
    let package = package(serde_json::json!([]), serde_json::json!([TEXT]), "hello");
    let (mut service, registry) = service(&package);
    let id = start(&mut service, &reference(&registry), &context("secret"));
    let binding = service.bind(&id, WebPlatform::Macos).unwrap();
    for which in 0..4 {
        let mut wrong = source(&binding);
        match which {
            0 => wrong.origin = "https://evil.test",
            1 => wrong.main_frame = false,
            2 => wrong.document_epoch += 1,
            _ => wrong.runtime_id = "other-view",
        }
        assert!(service.invocation(&binding, wrong).is_err());
    }
    let replacement = service.bind(&id, WebPlatform::Macos).unwrap();
    assert_ne!(replacement.runtime_id(), binding.runtime_id());
    assert!(service.invocation(&binding, source(&binding)).is_err());
    assert!(service.invocation(&replacement, source(&binding)).is_err());
    assert!(service
        .invocation(&replacement, source(&replacement))
        .is_ok());
    let another = start(&mut service, &reference(&registry), &context("other"));
    assert_ne!(id, another);
    assert!(service
        .invocation(&replacement, source(&replacement))
        .is_err());
    let binding = service.bind(&another, WebPlatform::Macos).unwrap();
    assert!(service.current_app(&binding, source(&binding)).is_err());
    service.close_document(&binding);
    assert!(service.invocation(&binding, source(&binding)).is_err());
}

#[tokio::test(start_paused = true)]
async fn hide_revokes_immediately_preserves_input_below_15s_and_expires_at_15s() {
    let package = package(
        serde_json::json!([{"name":"context.read","types":[TEXT]}]),
        serde_json::json!([TEXT]),
        "hello",
    );
    let (mut service, registry) = service(&package);
    let id = start(&mut service, &reference(&registry), &context("keep me"));
    let binding = service.bind(&id, WebPlatform::Macos).unwrap();
    service.suspend();
    assert!(service.invocation(&binding, source(&binding)).is_err());
    tokio::time::advance(Duration::from_secs(14)).await;
    let resumed = service.bind(&id, WebPlatform::Macos).unwrap();
    assert_eq!(
        service
            .invocation(&resumed, source(&resumed))
            .unwrap()
            .input,
        WebInput::Text {
            source: ContextSource::SelectedText,
            text: "keep me".into()
        }
    );
    service.suspend();
    tokio::time::advance(Duration::from_secs(14)).await;
    service.suspend(); // Does not extend retention.
    tokio::time::advance(Duration::from_secs(1)).await;
    assert!(service.bind(&id, WebPlatform::Macos).is_err());
}

#[test]
fn update_revokes_references_documents_and_same_ids_have_new_qualifications() {
    let old = package(serde_json::json!([]), serde_json::json!([TEXT]), "old");
    let new = package(serde_json::json!([]), serde_json::json!([TEXT]), "new JS");
    let (mut service, registry) = service(&old);
    let command = reference(&registry);
    let id = start(&mut service, &command, &context("old"));
    let binding = service.bind(&id, WebPlatform::Macos).unwrap();
    let next = catalog(&new);
    let updated = service.prepare_registry(&next, &registry).unwrap();
    assert_eq!(command.action_id(), reference(&updated).action_id());
    assert_ne!(command, reference(&updated));
    service.replace_catalog(next);
    assert!(service
        .start(&command, &context("old"), 0, 0, None, "test")
        .is_err());
    assert!(service.invocation(&binding, source(&binding)).is_err());
    assert!(service
        .start(&reference(&updated), &context("new"), 0, 0, None, "test")
        .is_ok());
}

#[test]
fn source_replacement_and_registration_collision_fail_without_partial_publication() {
    let package = package(serde_json::json!([]), serde_json::json!([TEXT]), "hello");
    let (service, registry) = service(&package);
    let mut changed = approval(&package);
    changed.source_id = "different-publisher".into();
    let next = WebPluginCatalog::prepare(WebPlatform::Macos, [(&package, changed)]).unwrap();
    assert!(service.prepare_registry(&next, &registry).is_err());
    let mut conflict = ActionRegistry::default();
    struct CollisionHandler;
    impl crate::core::action::handler::ActionHandler for CollisionHandler {
        fn execute(
            &self,
            _: &crate::core::context::ResolvedContext,
            _: &dyn anywhere_platform::Platform,
        ) -> anyhow::Result<crate::core::action::handler::ExecutionOutput> {
            Ok(crate::core::action::handler::ExecutionOutput::dismiss())
        }
    }
    let definition = crate::core::action::descriptor::ActionDefinition {
        localized_titles: Default::default(),
        id: "web:dev.example.tool:open".into(),
        title: "collision".into(),
        subtitle: None,
        shortcut: None,
        accepts: vec![],
        executor: ActionExecutor::Native(crate::core::action::handler::ActionHandlerRef::Static(
            &CollisionHandler,
        )),
        availability: Default::default(),
        base_priority: 0,
        icon: "code".into(),
        group_id: "tools".into(),
        aliases: vec![],
        keywords: vec![],
        owning_app: None,
        menu_path: vec![],
        primary_action: false,
        search_title: None,
    };
    conflict.register(definition).unwrap();
    assert!(service
        .prepare_registry(&catalog(&package), &conflict)
        .is_err());
    assert_eq!(conflict.commands().count(), 1);
    assert_eq!(
        reference(&registry).action_id(),
        "web:dev.example.tool:open"
    );
}

#[tokio::test]
async fn application_executes_committed_candidate_records_only_ready_and_revokes_on_activation() {
    let app = app();
    let package = package(
        serde_json::json!([{"name":"context.currentApp"}]),
        serde_json::json!([]),
        "hello",
    );
    app.publish_web_catalog(catalog(&package)).unwrap();
    let session_id = app.begin_activation().unwrap();
    let registry = app.resolver.base_registry();
    let candidate = offers(&registry, "Text Pad", &[], None).remove(0);
    let candidate_id = candidate.presentation.id.clone();
    {
        let mut session = app.session().unwrap();
        session.identity.source_app = "before.app".into();
        session.identity.frontmost = Some(anywhere_platform::ApplicationInfo {
            bundle_id: "before.app".into(),
            name: "Before".into(),
            pid: 42,
            instance_id: Some("private process identity".into()),
        });
        session.execution.revision = Some(0);
        session.execution.action_catalog_version = Some(app.resolver.catalog.version());
        session
            .execution
            .candidates
            .insert(candidate_id.clone().into(), candidate);
    }
    let result = app.execute(session_id, 0, candidate_id).await.unwrap();
    assert!(result.succeeded(), "{:?}", result.error);
    assert!(!result.close_window);
    let HostView::WebPlugin { invocation_id } = result.view.unwrap() else {
        panic!("wrong view");
    };
    assert!(app
        .resolver
        .history
        .lock()
        .unwrap()
        .load_global()
        .unwrap()
        .is_empty());
    let binding = app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .unwrap();
    rpc_value(&app, &binding, "state", "state.subscribe").await;
    assert_eq!(
        serde_json::from_value::<Option<WebCurrentApp>>(
            rpc_value(&app, &binding, "app", "app.getSource").await
        )
        .unwrap(),
        Some(WebCurrentApp {
            id: "before.app".into(),
            name: "Before".into()
        })
    );
    assert_eq!(binding.content_digest(), package.digest());
    for id in ["ready1", "ready2"] {
        rpc_value(&app, &binding, id, "lifecycle.ready").await;
    }
    let reloaded = app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .unwrap();
    rpc_value(&app, &reloaded, "ready3", "lifecycle.ready").await;
    let usage = app.resolver.history.lock().unwrap().load_global().unwrap();
    assert_eq!(
        crate::core::ranking::usage::lookup_usage(
            &usage,
            "web:dev.example.tool:open",
            ENTRY_CONTEXT,
        )
        .execute_count,
        1
    );
    app.suspend_session(session_id).await.unwrap();
    assert!(app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .is_err());
    assert!(app.web_invocation(&reloaded, source(&reloaded)).is_err());
    app.begin_activation().unwrap();
    assert!(app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .is_err());
}

#[test]
fn current_app_aggregates_context_commands_and_global_tools_do_not_create_scopes() {
    let package = package(
        serde_json::json!([]),
        serde_json::json!([DIRECTORY]),
        "hello",
    );
    let (_, registry) = service(&package);
    let context = ResolvedContext::new(
        DIRECTORY,
        ContextValue::Directory("/selected".into()),
        ContextSource::FinderSelection,
        "test",
    );
    let mut facts = SessionFacts::default();
    facts.frontmost = Some(anywhere_platform::ApplicationInfo {
        bundle_id: "captured.app".into(),
        name: "Captured".into(),
        pid: 0,
        instance_id: None,
    });
    let search = ActionSearch::new(&registry, &|_, _| Default::default(), &facts, 0, |_| 0);
    let results = search.search_scoped(
        &Query::parse("Text Pad"),
        &[context],
        &[],
        Some("app.captured.app"),
    );
    assert_eq!(results.candidates.len(), 1);
    assert_eq!(results.candidates[0].context().unwrap().type_id, DIRECTORY);
    assert!(offers(&registry, "", &[], None).is_empty());
    let entry = crate::features::tools::EntrySource { search: &search };
    let shortcuts = entry.binding_offers(&[]);
    assert_eq!(shortcuts.len(), 1);
    assert_eq!(shortcuts[0].context().unwrap().type_id, ENTRY_CONTEXT);
    assert!(entry.binding_offers(&results.candidates).is_empty());
}

#[tokio::test]
async fn source_policy_changes_and_catalog_removal_revoke_issued_documents() {
    let app = app();
    let package = package(serde_json::json!([]), serde_json::json!([TEXT]), "hello");
    app.publish_web_catalog(catalog(&package)).unwrap();
    app.begin_activation().unwrap();
    let command = reference(&app.resolver.base_registry());
    let id = start(
        &mut app.web_plugins.lock().unwrap(),
        &command,
        &context("selected"),
    );
    let binding = app.bind_web_document(&id, WebPlatform::Macos).unwrap();
    let mut changed = approval(&package);
    changed.source_id = "unreviewed-new-source".into();
    let replacement = WebPluginCatalog::prepare(WebPlatform::Macos, [(&package, changed)]).unwrap();
    assert!(app.publish_web_catalog(replacement).is_err());
    assert!(app.web_invocation(&binding, source(&binding)).is_ok());
    app.set_capture_sources(false, false, false, false);
    assert!(app.web_invocation(&binding, source(&binding)).is_err());
    let id = start(
        &mut app.web_plugins.lock().unwrap(),
        &command,
        &context("another"),
    );
    let binding = app.bind_web_document(&id, WebPlatform::Macos).unwrap();
    app.publish_web_catalog(WebPluginCatalog::default())
        .unwrap();
    assert!(app.web_invocation(&binding, source(&binding)).is_err());
    assert!(app
        .resolver
        .base_registry()
        .get(&command.action_id())
        .is_none());
}

#[tokio::test]
async fn normal_window_document_survives_new_launcher_sessions_and_obeys_catalog_revocation() {
    let app = app();
    let package = package(serde_json::json!([]), serde_json::json!([TEXT]), "hello");
    app.publish_web_catalog(catalog(&package)).unwrap();
    let id = app.begin_activation().unwrap();
    let mut object = context("selected");
    object.session_id = id;
    let invocation = start(
        &mut app.web_plugins.lock().unwrap(),
        &reference(&app.resolver.base_registry()),
        &object,
    );
    let binding = app
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();
    let (tool, state, invocation) = app.tool_window(&binding).unwrap();
    let child = tool
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();
    assert_ne!(child.runtime_id(), binding.runtime_id());
    assert!(app.web_invocation(&child, source(&child)).is_err());
    let fresh = app.begin_activation().unwrap();
    app.suspend_session_now(fresh).unwrap();
    assert!(tool.is_session_active(state.session_id));
    assert!(tool.web_invocation(&child, source(&child)).is_ok());
    app.publish_web_catalog(Default::default()).unwrap();
    assert!(!tool.is_session_active(state.session_id));
    assert!(tool.web_invocation(&child, source(&child)).is_err());
}

#[tokio::test(start_paused = true)]
async fn delayed_disposal_cannot_close_a_reloaded_or_resumed_document() {
    let package = package(serde_json::json!([]), serde_json::json!([TEXT]), "hello");
    let (mut service, registry) = service(&package);
    let id = start(&mut service, &reference(&registry), &context("draft"));
    let first = service.bind(&id, WebPlatform::Macos).unwrap();
    let reloaded = service.bind(&id, WebPlatform::Macos).unwrap();
    service.close_document(&first);
    assert!(service.invocation(&reloaded, source(&reloaded)).is_ok());
    service.suspend();
    let resumed = service.resume(&reloaded, WebPlatform::Macos).unwrap();
    service.close_document(&reloaded);
    assert!(service.invocation(&resumed, source(&resumed)).is_ok());
    service.suspend();
    service.close_document(&resumed);
    assert!(service.resume(&resumed, WebPlatform::Macos).is_err());
}

/// Exercise the same capability and usage path as the SDK, not a parallel facade.
pub(super) async fn rpc_value(
    app: &Application,
    binding: &WebDocumentBinding,
    id: &str,
    method: &str,
) -> serde_json::Value {
    let frame =
        serde_json::json!({"protocol":2,"requestId":id,"method":method,"params":{}}).to_string();
    let reply = app
        .dispatch_web_message(binding, source(binding), &frame)
        .await;
    let result: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert!(result.get("error").is_none(), "{result}");
    result["result"]["value"].clone()
}

#[tokio::test]
async fn poisoned_locks_still_revoke_web_and_capture_while_denying_rpc() {
    fn poison_mutex<T>(mutex: &std::sync::Mutex<T>) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison lock");
        }));
    }

    let pkg = package(
        serde_json::json!([{"name":"context.read","types":["core.text"]}]),
        serde_json::json!([]),
        "hello",
    );
    let app = Arc::new(app());
    app.publish_web_catalog(catalog(&pkg)).unwrap();

    let session = app.begin_activation().unwrap();
    let state = app
        .update_context_input(session, "Text Pad".into(), 1, None, InputMode::Search)
        .await
        .unwrap()
        .unwrap();
    let candidate = state
        .candidates
        .iter()
        .find(|candidate| candidate.command_id.as_deref() == Some("web:dev.example.tool:open"))
        .unwrap();
    let result = app.execute(session, 1, candidate.id.clone()).await.unwrap();
    let HostView::WebPlugin { invocation_id } = result.view.unwrap() else {
        panic!("expected WebPlugin view");
    };
    let binding = app
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .unwrap();
    assert!(app.web_invocation(&binding, source(&binding)).is_ok());

    poison_mutex(app.web_plugins.mutex());
    app.context_capture.poison_policy_for_test();

    // Authorization / RPC rejects on poisoned web_plugins lock without panicking.
    let cancel_frame =
        serde_json::json!({"protocol":2,"requestId":"req-1","method":"lifecycle.ready","params":{}})
            .to_string();
    let reply = app
        .dispatch_web_message(&binding, source(&binding), &cancel_frame)
        .await;
    let parsed: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(parsed["error"]["code"], "HOST_FAILURE");

    // Revocation paths recover and invalidate Web documents and capture policy.
    app.set_capture_sources(false, false, false, false);
    assert!(app.web_invocation(&binding, source(&binding)).is_err());

    // A fresh app with a live bound document verifies replace_registry revocation on a poisoned lock.
    let app2 = Arc::new(self::app());
    app2.publish_web_catalog(catalog(&pkg)).unwrap();
    let replacement = app2.begin_activation().unwrap();
    let state = app2
        .update_context_input(replacement, "Text Pad".into(), 1, None, InputMode::Search)
        .await
        .unwrap()
        .unwrap();
    let candidate = state
        .candidates
        .iter()
        .find(|candidate| candidate.command_id.as_deref() == Some("web:dev.example.tool:open"))
        .unwrap();
    let result = app2
        .execute(replacement, 1, candidate.id.clone())
        .await
        .unwrap();
    let HostView::WebPlugin { invocation_id } = result.view.unwrap() else {
        panic!("expected WebPlugin view");
    };
    let bound_before_deactivate = app2
        .bind_web_document(&invocation_id, WebPlatform::Macos)
        .unwrap();
    poison_mutex(app2.web_plugins.mutex());
    app2.replace_registry(ActionRegistry::default());
    assert!(app2
        .web_invocation(&bound_before_deactivate, source(&bound_before_deactivate))
        .is_err());
}

#[tokio::test]
async fn catalog_republish_preserves_unchanged_packages_and_standalone_tool_windows() {
    let app = Arc::new(self::app());
    let keep = package_named(
        "dev.example.keep",
        serde_json::json!([]),
        serde_json::json!([TEXT]),
        "keep-body-v1",
    );
    let update_v1 = package_named(
        "dev.example.update",
        serde_json::json!([]),
        serde_json::json!([TEXT]),
        "update-body-v1",
    );
    let update_v2 = package_named(
        "dev.example.update",
        serde_json::json!([]),
        serde_json::json!([TEXT]),
        "update-body-v2",
    );

    let initial = WebPluginCatalog::prepare(
        WebPlatform::Macos,
        [(&keep, approval(&keep)), (&update_v1, approval(&update_v1))],
    )
    .unwrap();
    app.publish_web_catalog(initial).unwrap();
    let session_id = app.begin_activation().unwrap();
    app.update_context_input(session_id, "secret".into(), 1, None, InputMode::Search)
        .await
        .unwrap();

    // Open a standalone tool window for the unchanged package (`keep`), then open a
    // second invocation + tool window for `update_v1`.
    let mut ctx = context("secret");
    ctx.session_id = session_id;
    let registry = app.resolver.base_registry();
    let keep_ref = match &registry.get("web:dev.example.keep:open").unwrap().executor {
        ActionExecutor::WebCommand(command) => command.clone(),
        _ => panic!("expected keep command"),
    };
    let keep_inv = start(&mut app.web_plugins.lock().unwrap(), &keep_ref, &ctx);
    let keep_binding = app
        .bind_web_document(&keep_inv, WebPlatform::Macos)
        .unwrap();
    let (keep_window, _, keep_win_inv) = app.tool_window(&keep_binding).unwrap();
    let keep_win_binding = keep_window
        .bind_web_document(&keep_win_inv, WebPlatform::Macos)
        .unwrap();

    // Re-open `keep_binding` as the parent document while updating `update` from v1 to v2.
    let next = WebPluginCatalog::prepare(
        WebPlatform::Macos,
        [(&keep, approval(&keep)), (&update_v2, approval(&update_v2))],
    )
    .unwrap();
    app.publish_web_catalog(next).unwrap();
    assert!(app
        .web_invocation(&keep_binding, source(&keep_binding))
        .is_ok());
    assert!(keep_window
        .web_invocation(&keep_win_binding, source(&keep_win_binding))
        .is_ok());

    // Now open a standalone tool window for `update_v2`, then remove `update` only:
    // `update_window` revokes while `keep_window` and parent `keep_binding` stay live.
    let updated_registry = app.resolver.base_registry();
    let update_ref = match &updated_registry
        .get("web:dev.example.update:open")
        .unwrap()
        .executor
    {
        ActionExecutor::WebCommand(command) => command.clone(),
        _ => panic!("expected update command"),
    };
    let update_inv = start(&mut app.web_plugins.lock().unwrap(), &update_ref, &ctx);
    let update_binding = app
        .bind_web_document(&update_inv, WebPlatform::Macos)
        .unwrap();
    let (update_window, _, update_win_inv) = app.tool_window(&update_binding).unwrap();
    let update_win_binding = update_window
        .bind_web_document(&update_win_inv, WebPlatform::Macos)
        .unwrap();

    let only_keep =
        WebPluginCatalog::prepare(WebPlatform::Macos, [(&keep, approval(&keep))]).unwrap();
    app.publish_web_catalog(only_keep).unwrap();

    assert!(keep_window
        .web_invocation(&keep_win_binding, source(&keep_win_binding))
        .is_ok());
    assert!(app
        .web_invocation(&update_binding, source(&update_binding))
        .is_err());
    assert!(update_window
        .web_invocation(&update_win_binding, source(&update_win_binding))
        .is_err());
}

struct StaticFileSearchSource(Vec<anywhere_platform::FileSearchHit>, Arc<ActionRegistry>);

#[async_trait::async_trait]
impl crate::core::search::candidate_source::AsyncCandidateSource for StaticFileSearchSource {
    fn accepts_mode(&self, mode: InputMode) -> bool {
        mode == InputMode::FileSearch
    }
    fn id(&self) -> &'static str {
        "files"
    }
    fn accepts(&self, query: &str) -> bool {
        crate::features::filesystem::search::eligible_query(query)
    }
    async fn candidates(
        &self,
        query: &str,
        _: crate::core::context::ExecutionContext,
    ) -> anyhow::Result<Vec<Candidate>> {
        Ok(crate::features::filesystem::search::file_candidates(
            self.0.clone(),
            query,
            &self.1,
        ))
    }
}

#[tokio::test]
async fn file_search_object_actions_include_web_commands_and_block_replaced_targets() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let file_path = root.join("readme.md");
    let secret_path = root.join("secret.md");
    std::fs::write(&file_path, "hello").unwrap();
    std::fs::write(&secret_path, "secret").unwrap();

    let pkg = package(
        serde_json::json!([
            {"name": "context.read", "types": ["core.file"]},
            {"name": "resources.read"},
            {"name": "preview.open"}
        ]),
        serde_json::json!(["core.file"]),
        "<!doctype html><html><body>ok</body></html>",
    );
    let mut base = ActionRegistry::default();
    for bundle in crate::features::builtin_action_bundles() {
        base.register_bundle(bundle).unwrap();
    }
    let registry = Arc::new(base.clone());
    let mut app = Application::new(
        Arc::new(crate::application::source_catalog_tests::QuietPlatform),
        base,
        Box::<MemoryUsage>::default(),
        vec![],
    );
    app.configure_file_search(
        true,
        anywhere_platform::FileSearchOptions {
            roots: vec![root.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    app.register_async_candidate_source(Arc::new(StaticFileSearchSource(
        vec![anywhere_platform::FileSearchHit {
            path: file_path.clone(),
            is_directory: false,
        }],
        registry,
    )))
    .unwrap();
    let catalog = WebPluginCatalog::prepare(WebPlatform::Macos, [(&pkg, approval(&pkg))]).unwrap();
    app.publish_web_catalog(catalog).unwrap();

    let session = app.activate().await.unwrap().unwrap();
    app.update_context_input(
        session.session_id,
        "readme".into(),
        1,
        None,
        InputMode::FileSearch,
    )
    .await
    .unwrap();
    let file_row = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let state = app.latest_state(session.session_id).unwrap();
            if let Some(hit) = state
                .candidates
                .iter()
                .find(|c| c.kind == CandidateKind::File)
            {
                break hit.clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let actions = app
        .file_actions(session.session_id, 1, file_row.id)
        .unwrap();
    let web_action = actions
        .iter()
        .find(|a| a.command_id.as_deref() == Some("web:dev.example.tool:open"))
        .expect("matching WebCommand must appear in File Search actions");

    let ok = app
        .execute(session.session_id, 1, web_action.id.clone())
        .await
        .unwrap();
    assert_eq!(ok.status, ActionStatus::Succeeded);
    assert!(matches!(ok.view, Some(HostView::WebPlugin { .. })));

    // Replacing the searched regular file with a symlink before execution must fail cleanly.
    std::fs::remove_file(&file_path).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret_path, &file_path).unwrap();
    let blocked = app
        .execute(session.session_id, 1, web_action.id.clone())
        .await
        .unwrap();
    assert_eq!(blocked.status, ActionStatus::Failed);
}

#[test]
fn hybrid_package_blocks_webview_pre_dispatch_while_preserving_background_and_list() {
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "id": "dev.example.hybrid",
        "name": "Hybrid",
        "version": "1.0.0",
        "apiVersion": "2",
        "platforms": ["macos"],
        "entry": "index.html",
        "permissions": [{"name": "context.read", "types": [TEXT]}],
        "background": {
            "entry": "background.js"
        },
        "commands": [
            {"id": "open", "title": "Web View", "accepts": [TEXT], "entrypoint": "workspace"},
            {"id": "bg", "title": "Background", "accepts": [TEXT], "entrypoint": "bg", "runtime": "background"},
            {"id": "list", "title": "List", "accepts": [TEXT], "entrypoint": "list", "runtime": "list"}
        ]
    });
    let pkg = verified_package(
        manifest,
        &[
            ("index.html", b"hello"),
            ("background.js", b"export default {};"),
        ],
    );
    let catalog = WebPluginCatalog::prepare(WebPlatform::Macos, [(&pkg, approval(&pkg))]).unwrap();
    let registry = catalog
        .append_to(&ActionRegistry::default(), false)
        .unwrap();

    let web_def = registry.get("web:dev.example.hybrid:open").unwrap();
    let bg_def = registry.get("web:dev.example.hybrid:bg").unwrap();
    let list_def = registry.get("web:dev.example.hybrid:list").unwrap();
    assert!(matches!(
        web_def.availability,
        crate::core::action::availability::AvailabilityRule::Disabled { .. }
    ));
    assert!(matches!(
        bg_def.availability,
        crate::core::action::availability::AvailabilityRule::Enabled
    ));
    assert!(matches!(
        list_def.availability,
        crate::core::action::availability::AvailabilityRule::Enabled
    ));

    let mut service = WebPluginService {
        web_ui_supported: false,
        ..Default::default()
    };
    service.replace_catalog(catalog);

    let crate::core::action::descriptor::ActionExecutor::WebCommand(web_cmd) = &web_def.executor
    else {
        panic!("expected WebCommand");
    };
    let crate::core::action::descriptor::ActionExecutor::WebCommand(bg_cmd) = &bg_def.executor
    else {
        panic!("expected WebCommand");
    };
    let err = service
        .start(web_cmd, &context("text"), 1, 1, None, "Finder")
        .unwrap_err();
    assert!(err.to_string().contains("WebView-free"));
    assert!(matches!(
        service
            .start(bg_cmd, &context("text"), 1, 1, None, "Finder")
            .unwrap(),
        HostView::WebPlugin { .. }
    ));
}
