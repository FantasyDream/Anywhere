use super::{tests::*, *};
use crate::core::context::{ContextValue, ExecutionContext, ResolvedContext};
use crate::Application;
use anywhere_protocol::{web_plugin::*, *};
use serde_json::{json, Value};
use std::{
    io::{Cursor, Write},
    sync::Arc,
    time::Duration,
};
use zip::{write::SimpleFileOptions, ZipWriter};

pub(super) fn background_package(
    code: &str,
    permissions: Value,
) -> anywhere_plugin::web::VerifiedWebPackage {
    let manifest = json!({"schemaVersion":1,"id":"dev.example.background","name":"Background","version":"1.0.0","apiVersion":"2","platforms":["macos"],"permissions":permissions,
        "background":{"entry":"background.js","resolvers":[{"id":"parse","accepts":["core.text"],"produces":["plugin.dev.example.background.result"],"entrypoint":"parse"}]},
        "commands":[{"id":"copy","title":"Copy parsed value","accepts":["plugin.dev.example.background.result"],"runtime":"background","entrypoint":"copy"}]});
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ("background.js", code.as_bytes().to_vec()),
    ] {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    anywhere_plugin::web::VerifiedWebPackage::read(Cursor::new(zip.finish().unwrap().into_inner()))
        .unwrap()
}
fn permissions() -> Value {
    json!([{"name":"context.read","types":["core.text","plugin.dev.example.background.result"]},{"name":"clipboard.writeText"}])
}
pub(super) fn install(
    app: &Application,
    root: &std::path::Path,
    package: &anywhere_plugin::web::VerifiedWebPackage,
) -> WebPackageStore {
    let file = root.join("source.awplugin");
    package
        .write_archive(std::fs::File::create(&file).unwrap())
        .unwrap();
    let mut store = WebPackageStore::open(root.join("managed"), WebPlatform::Macos, app).unwrap();
    let review = store.inspect(&file).unwrap();
    store.approve(app, &review.token).unwrap();
    store
}

#[tokio::test]
async fn automatic_resolver_cannot_write_and_outputs_remain_package_owned() {
    let code = r#"export async function parse() {
      const result=JSON.parse(__anywhereInvoke('clipboard.writeText', '{"text":"wrong"}'));
      return [{typeId:'plugin.dev.example.background.result', value:result.error.code}];
    } export function copy() {}"#;
    let app = app();
    let root = tempfile::tempdir().unwrap();
    let package = background_package(code, permissions());
    let mut store = install(&app, root.path(), &package);
    let providers = app
        .resolver
        .catalog
        .providers()
        .unwrap()
        .providers()
        .to_vec();
    let provider = providers
        .iter()
        .find(|p| p.descriptor().id.starts_with("web."))
        .unwrap();
    let output = provider
        .resolve(&context("hello"), &ExecutionContext::detached(0, 0))
        .await
        .unwrap();
    let capture = ContextCapturePresentation {
        source: ContextSource::Clipboard,
        status: ContextCaptureStatus::Captured,
        captured_at_ms: 1000,
        clipboard_age_ms: Some(0),
        text: Some("custom-value".into()),
    };
    assert!(app
        .choose_activation_input(&[capture], 1000, false, true, true)
        .is_some());
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].type_id, "plugin.dev.example.background.result");
    assert_eq!(output[0].value.text(), "\"PERMISSION_DENIED\"");
    let registry = app.resolver.base_registry();
    assert!(offers(&registry, "", &[], None).is_empty());
    assert_eq!(offers(&registry, "", &output, None).len(), 1);
    store
        .set_enabled(&app, &package.manifest().id, false)
        .unwrap();
    assert!(provider
        .resolve(&context("hello"), &ExecutionContext::detached(0, 0))
        .await
        .is_err());
    assert!(!app
        .resolver
        .catalog
        .providers()
        .unwrap()
        .ids()
        .iter()
        .any(|id| id.starts_with("web.")));
}

#[tokio::test]
async fn undeclared_native_contexts_and_changed_script_bytes_are_rejected() {
    let app = app();
    let root = tempfile::tempdir().unwrap();
    let package = background_package("export function parse(){return [{typeId:'core.file',value:'/private/secret'}]} export function copy(){}", permissions());
    let _store = install(&app, root.path(), &package);
    let provider = app
        .resolver
        .catalog
        .providers()
        .unwrap()
        .providers()
        .iter()
        .find(|p| p.descriptor().id.starts_with("web."))
        .unwrap()
        .clone();
    assert!(provider
        .resolve(&context("hello"), &ExecutionContext::detached(0, 0))
        .await
        .is_err());
    let file = root
        .path()
        .join("managed")
        .join(package.digest())
        .join("assets/background.js");
    std::fs::write(file, "export function parse(){return []}").unwrap();
    assert!(provider
        .resolve(&context("hello"), &ExecutionContext::detached(0, 0))
        .await
        .is_err());
}

#[tokio::test]
async fn headless_actions_use_installed_grants_and_retire_their_internal_binding() {
    let code = r#"export function parse(){return []} export function copy(){
      const result=JSON.parse(__anywhereInvoke('clipboard.writeText', '{"text":"synthetic"}'));
      if(result.error) throw Error(result.error.code);
    }"#;
    for allowed in [true, false] {
        let app = app();
        let root = tempfile::tempdir().unwrap();
        let mut grants = permissions();
        if !allowed {
            grants.as_array_mut().unwrap().pop();
        }
        let package = background_package(code, grants);
        let _store = install(&app, root.path(), &package);
        let id = app.begin_activation().unwrap();
        let registry = app.resolver.base_registry();
        let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
            .get("web:dev.example.background:copy")
            .unwrap()
            .executor
        else {
            panic!("command missing")
        };
        let mut input = ResolvedContext::new(
            "plugin.dev.example.background.result",
            ContextValue::Extension("{}".into()),
            ContextSource::UserInput,
            "test",
        );
        input.session_id = id;
        let invocation = start_broker(&app.web_plugins, command, &input);
        let result = app
            .run_headless_web_action(
                Some(&HostView::WebPlugin {
                    invocation_id: invocation,
                }),
                id,
                0,
            )
            .await;
        assert_eq!(result.is_ok(), allowed);
        assert!(app.web_plugins.is_idle());
    }
}

#[tokio::test]
async fn closing_or_replacing_a_background_document_cancels_its_job() {
    let package = background_package(
        "export function parse(){return []} export function copy(){while(true){}}",
        permissions(),
    );
    let app = Arc::new(app());
    let root = tempfile::tempdir().unwrap();
    let _store = install(&app, root.path(), &package);
    let id = app.begin_activation().unwrap();
    let registry = app.resolver.base_registry();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
        .get("web:dev.example.background:copy")
        .unwrap()
        .executor
    else {
        panic!("command missing")
    };
    let mut input = ResolvedContext::new(
        "plugin.dev.example.background.result",
        ContextValue::Extension("{}".into()),
        ContextSource::UserInput,
        "test",
    );
    input.session_id = id;
    for replace in [false, true] {
        let invocation = start_broker(&app.web_plugins, command, &input);
        let binding = app
            .bind_web_document(&invocation, WebPlatform::Macos)
            .unwrap();
        let work = {
            let app = app.clone();
            let binding = binding.clone();
            tokio::spawn(async move { app.run_background_command(&binding).await })
        };
        tokio::time::timeout(Duration::from_secs(2), async {
            while !app.web_plugins.has_background(binding.runtime_id()) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let replacement = replace.then(|| start_broker(&app.web_plugins, command, &input));
        app.close_web_document(&binding).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), work)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert!(app.web_plugins.has_no_backgrounds());
        if let Some(invocation) = replacement {
            let next = app
                .bind_web_document(&invocation, WebPlatform::Macos)
                .unwrap();
            assert!(app.web_document_is_background(&next).unwrap());
            app.close_web_document(&next).unwrap();
        }
    }
}

#[tokio::test]
async fn dropping_a_headless_execution_retires_its_binding_and_job() {
    let package = background_package(
        "export function parse(){return []} export function copy(){while(true){}}",
        permissions(),
    );
    let app = Arc::new(app());
    let root = tempfile::tempdir().unwrap();
    let _store = install(&app, root.path(), &package);
    let id = app.begin_activation().unwrap();
    let registry = app.resolver.base_registry();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
        .get("web:dev.example.background:copy")
        .unwrap()
        .executor
    else {
        panic!("command missing")
    };
    let mut input = ResolvedContext::new(
        "plugin.dev.example.background.result",
        ContextValue::Extension("{}".into()),
        ContextSource::UserInput,
        "test",
    );
    input.session_id = id;
    let invocation = start_broker(&app.web_plugins, command, &input);
    let work = {
        let app = app.clone();
        tokio::spawn(async move {
            app.run_headless_web_action(
                Some(&HostView::WebPlugin {
                    invocation_id: invocation,
                }),
                id,
                0,
            )
            .await
        })
    };
    tokio::time::timeout(Duration::from_secs(2), async {
        while app.web_plugins.has_no_backgrounds() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    work.abort();
    assert!(work.await.unwrap_err().is_cancelled());
    assert!(app.web_plugins.is_idle());
}

#[tokio::test]
async fn removing_resolvers_restarts_the_graph_without_publishing_stale_plugin_contexts() {
    let app = app();
    let root = tempfile::tempdir().unwrap();
    let package = background_package("export function parse(){return [{typeId:'plugin.dev.example.background.result',value:{ok:true}}]} export function copy(){}", permissions());
    let mut store = install(&app, root.path(), &package);
    let id = app.begin_activation().unwrap();
    app.update_context_input(id, "hello".into(), 1, None, InputMode::Content)
        .await
        .unwrap();
    assert!(app
        .session()
        .unwrap()
        .resolution
        .committed_contexts
        .iter()
        .any(|c| c.type_id.starts_with("plugin.")));
    store
        .set_enabled(&app, &package.manifest().id, false)
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let done = {
                let session = app.session().unwrap();
                session.state.revision == 2 && session.state.context_complete
            };
            if done {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!app
        .session()
        .unwrap()
        .resolution
        .committed_contexts
        .iter()
        .any(|c| c.type_id.starts_with("plugin.")));
}

#[tokio::test]
async fn headless_context_reads_preserve_unicode_larger_than_a_webview_frame() {
    let code = "export function parse(){return []} export function copy(){const reply=JSON.parse(__anywhereInvoke('context.get','{}'));if(reply.error)throw Error(reply.error.code);return reply.value.value.payload.length}";
    let app = app();
    let root = tempfile::tempdir().unwrap();
    let package = background_package(code, permissions());
    let _store = install(&app, root.path(), &package);
    let id = app.begin_activation().unwrap();
    let registry = app.resolver.base_registry();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
        .get("web:dev.example.background:copy")
        .unwrap()
        .executor
    else {
        panic!("command")
    };
    let mut input = ResolvedContext::new(
        "plugin.dev.example.background.result",
        ContextValue::Extension(json!({"payload":"中🚀".repeat(30000)}).to_string().into()),
        ContextSource::UserInput,
        "test",
    );
    input.session_id = id;
    let invocation = start_broker(&app.web_plugins, command, &input);
    let binding = app
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();
    assert_eq!(
        app.run_background_command(&binding).await.unwrap(),
        json!(90000)
    );
    app.close_web_document(&binding).unwrap();
}

#[tokio::test]
async fn background_usage_is_recorded_after_valid_feedback_through_launcher() {
    let cases = [
        (
            "return {message:'Copied', closeWindow:false}",
            true,
            Some("Copied"),
            false,
        ),
        ("return {message:'Copied'}", true, Some("Copied"), false),
        ("return undefined", true, None, true),
        ("return {message:null}", false, None, false),
        ("return ['private']", false, None, false),
        (
            "throw Error('sensitive execution body')",
            false,
            None,
            false,
        ),
    ];
    for (body, succeeds, text, closes) in cases {
        let app = app();
        let root = tempfile::tempdir().unwrap();
        let source = format!("export function parse(){{return [{{typeId:'plugin.dev.example.background.result',value:1}}]}} export function copy(){{{body}}}");
        let _store = install(
            &app,
            root.path(),
            &background_package(&source, permissions()),
        );
        let session = app.begin_activation().unwrap();
        let result = app
            .update_context_input(session, "fixture".into(), 1, None, InputMode::Content)
            .await
            .unwrap()
            .unwrap();
        let action = result
            .candidates
            .iter()
            .find(|candidate| {
                candidate.command_id.as_deref() == Some("web:dev.example.background:copy")
            })
            .unwrap();
        let response = app.execute(session, 1, action.id.clone()).await.unwrap();
        assert_eq!(
            response.succeeded(),
            succeeds,
            "{body}: {:?}",
            response.error
        );
        assert_eq!(response.output_text.as_deref(), text, "{body}");
        assert_eq!(response.close_window, closes, "{body}");
        let history = app.resolver.history.lock().unwrap().load_global().unwrap();
        assert_eq!(history.len(), usize::from(succeeds), "{body}");
        let diagnostics = app.web_package_diagnostics("dev.example.background");
        assert_eq!(diagnostics.is_empty(), succeeds, "{body}");
        assert!(diagnostics
            .iter()
            .all(|summary| !summary.contains("sensitive")));
    }
}

#[tokio::test(start_paused = true)]
async fn headless_background_call_enforces_rpc_timeout() {
    let app = Arc::new(app());
    let root = tempfile::tempdir().unwrap();
    let package = background_package(
        "export function parse(){return []} export function copy(){}",
        permissions(),
    );
    let _store = install(&app, root.path(), &package);
    let held = app
        .web_rpc_workers
        .clone()
        .acquire_many_owned(anywhere_protocol::web_bridge::MAX_RUNNING as u32)
        .await
        .unwrap();
    let session = app.begin_activation().unwrap();
    let registry = app.resolver.base_registry();
    let crate::core::action::descriptor::ActionExecutor::WebCommand(command) = &registry
        .get("web:dev.example.background:copy")
        .unwrap()
        .executor
    else {
        panic!("command missing")
    };
    let mut input = ResolvedContext::new(
        "plugin.dev.example.background.result",
        ContextValue::Extension("{}".into()),
        ContextSource::UserInput,
        "test",
    );
    input.session_id = session;
    let invocation = start_broker(&app.web_plugins, command, &input);
    let binding = app
        .bind_web_document(&invocation, WebPlatform::Macos)
        .unwrap();

    let call = {
        let app = app.clone();
        let binding = binding.clone();
        tokio::spawn(async move {
            app.dispatch_background_call(
                &binding,
                "bg-timeout".into(),
                anywhere_protocol::web_bridge::WebCall::ClipboardWrite {
                    text: "late".into(),
                },
            )
            .await
        })
    };
    while !app.web_plugins.has_pending_rpc(&invocation, "bg-timeout") {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(
        anywhere_protocol::web_bridge::REQUEST_TIMEOUT_MS + 100,
    ))
    .await;
    let err = call.await.unwrap().unwrap_err();
    assert_eq!(
        err.code,
        anywhere_protocol::web_bridge::WebErrorCode::Timeout
    );
    assert!(app.web_plugins.has_no_pending_rpcs(&invocation));
    app.close_web_document(&binding).unwrap();
    drop(held);
    assert!(app.web_plugins.is_idle());
}
