use super::{
    packages::NativePackageStore,
    service::NATIVE_WORKSPACE_ROUTE,
    storage_namespace,
    workspace::{ComputeOutcome, ComputeTrigger, PasteOutcome},
};
use crate::{
    application::Application,
    core::{
        action::descriptor::{ActionExecutor, ActionRegistry, NativePluginCommandRef},
        context::{ContextSource, ContextValue, ExecutionContext, ResolvedContext},
        ranking::{score::UsageStats, usage::MemoryUsage},
        search::{engine::ActionSearch, query::Query},
        session::facts::SessionFacts,
    },
    persistence::module_storage::ModuleStorageHost,
};
use anyhow::Result;
use anywhere_plugin::native::VerifiedNativePackage;
use anywhere_protocol::{
    native_plugin::{NativeInputPolicy, NativePlatform},
    ActionStatus, HostView, SessionId, TEXT,
};
use serde_json::{json, Value};
use std::{
    io::{Cursor, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
};
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Default)]
struct TestPlatform {
    writes: Mutex<Vec<String>>,
    fail_copy: AtomicBool,
}

impl anywhere_platform::ApplicationCatalog for TestPlatform {}
impl anywhere_platform::ApplicationHost for TestPlatform {
    fn frontmost_application(&self) -> Result<Option<anywhere_platform::ApplicationInfo>> {
        Ok(None)
    }
}
impl anywhere_platform::ContextReader for TestPlatform {
    fn application_directory(
        &self,
        _: &anywhere_platform::ApplicationInfo,
    ) -> Result<Option<std::path::PathBuf>> {
        Ok(None)
    }
}
impl anywhere_platform::ClipboardHost for TestPlatform {
    fn copy_text(&self, text: &str) -> Result<()> {
        if self.fail_copy.load(Ordering::Acquire) {
            anyhow::bail!("clipboard unavailable");
        }
        self.writes.lock().unwrap().push(text.to_owned());
        Ok(())
    }
}
impl anywhere_platform::FileSearchHost for TestPlatform {}
impl anywhere_platform::ResourceOpener for TestPlatform {
    fn open_url(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn open_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn reveal_file(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_directory(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn open_terminal(&self, _: &Path) -> Result<()> {
        Ok(())
    }
}
impl anywhere_platform::MenuHost for TestPlatform {}
impl anywhere_platform::GitHost for TestPlatform {}
impl anywhere_platform::BrowserWorkbenchHost for TestPlatform {}

const SCRIPT: &str = r#"
const READ = h => __anywhereNativeRead(JSON.stringify(h));
const WRITE = t => JSON.parse(__anywhereNativeWrite(t));
const CALL = (m, p) => JSON.parse(__anywhereNativeCall(m, JSON.stringify(p)));
const TRY_CALL = (m, p) => {
  try {
    return {ok: true, value: CALL(m, p)};
  } catch (error) {
    return {ok: false, error: String(error)};
  }
};
const CTX = c => c && c.text ? READ(c.text) : null;

export default {
  async __anywhereDispatch(event) {
    switch (event.event) {
      case 'resolve': {
        if (event.resolverId === 'blocked') {
          CALL('storage.get', {key: 'indent'});
        }
        const text = CTX(event.input);
        if (text === null) {
          return {response: 'resolve', requestId: event.requestId, result: []};
        }
        return {
          response: 'resolve',
          requestId: event.requestId,
          result: [{
            typeId: 'plugin.dev.example.native.json',
            value: {text: event.input.text, ok: true},
          }],
        };
      }
      case 'command': {
        const text = CTX(event.input) ?? '';
        if (event.commandId === 'fail') throw new Error('command failed');
        if (event.commandId === 'clear') {
          CALL('storage.remove', {key:'indent'});
          if (CALL('storage.get', {key:'indent'}) !== null) throw new Error('not removed');
          return {response:'command', requestId:event.requestId, result:{}};
        }
        if (event.commandId === 'https') {
          const blocked = TRY_CALL('https.start', {method:'GET',url:'https://other.example.org/'});
          if (blocked.ok || !blocked.error.includes('PERMISSION_DENIED')) throw new Error('scope');
          const id = CALL('https.start', {method:'GET',url:'https://api.example.org/'});
          CALL('https.cancel', id);
          if (TRY_CALL('https.wait',id).ok) throw new Error('reused');
          return {response:'command', requestId:event.requestId, result:{}};
        }
        if (event.commandId === 'storage') {
          CALL('storage.set', {key: 'indent', value: 4});
          return {response: 'command', requestId: event.requestId, result: {message: 'stored'}};
        }
        if (event.commandId === 'copy-input') {
          return {
            response: 'command',
            requestId: event.requestId,
            result: {copied: event.input.text},
          };
        }
        if (event.commandId === 'read-indent') {
          const value = CALL('storage.get', {key: 'indent'});
          return {
            response: 'command',
            requestId: event.requestId,
            result: {copied: WRITE(String(value))},
          };
        }
        if (event.commandId === 'copy') {
          return {
            response: 'command',
            requestId: event.requestId,
            result: {copied: WRITE(text.toUpperCase())},
          };
        }
        return {response: 'command', requestId: event.requestId, result: {message: 'started'}};
      }
      case 'open':
      case 'contextChanged': {
        const text = CTX(event.context);
        if (text && text.includes('reuse')) {
          return {
            response: event.event,
            requestId: event.requestId,
            result: {source: event.context.text},
          };
        }
        if (text && text.startsWith('open-read:')) {
          const value = CALL('storage.get', {key: 'indent'});
          return {
            response: event.event,
            requestId: event.requestId,
            result: {source: WRITE(text + ':' + String(value))},
          };
        }
        if (text && text.startsWith('open-write:')) {
          const probe = TRY_CALL('storage.set', {key: 'indent', value: 9});
          return {
            response: event.event,
            requestId: event.requestId,
            result: {source: WRITE(text + ':' + (probe.ok ? 'allowed' : probe.error))},
          };
        }
        return {
          response: event.event,
          requestId: event.requestId,
          result: text === null ? {} : {source: WRITE(text.toUpperCase())},
        };
      }
      case 'compute': {
        if (event.request.formula.includes('wait')) {
          const until = Date.now() + 80;
          while (Date.now() < until) {}
        }
        if (event.request.formula.includes('explode')) {
          WRITE('temporary');
          throw new Error('compute failed');
        }
        const text = READ(event.request.source);
        if (event.request.formula.includes('leak')) WRITE('temporary');
        if (event.request.formula.includes('reuse-input')) {
          return {
            response: 'compute',
            requestId: event.requestId,
            result: {output: event.request.source, count: 1, spans: []},
          };
        }
        if (event.request.formula.includes('format-flag')) {
          return {
            response: 'compute',
            requestId: event.requestId,
            result: {
              output: WRITE(event.request.sourceFormatted ? 'reused' : 'formatted'),
              count: 1,
              spans: [],
            },
          };
        }
        if (event.request.formula.includes('storage-read')) {
          const value = CALL('storage.get', {key: 'indent'});
          return {
            response: 'compute',
            requestId: event.requestId,
            result: {output: WRITE(String(value)), count: 1, spans: []},
          };
        }
        if (event.request.formula.includes('storage-write')) {
          const probe = TRY_CALL('storage.set', {key: 'indent', value: 9});
          return {
            response: 'compute',
            requestId: event.requestId,
            result: {
              output: WRITE(probe.ok ? 'allowed' : probe.error),
              count: 1,
              spans: [],
              diagnostics: probe.ok
                ? []
                : [{target: 'formula', code: 'DENIED', message: probe.error}],
            },
          };
        }
        const formatted = WRITE(text.toUpperCase());
        const result = {
          formatted,
          selection: {start: 0, end: 0, direction: 'none'},
          output: formatted,
          count: 1,
          spans: [],
        };
        if (event.request.formula.includes('bad')) {
          result.diagnostics = [
            {target: 'formula', code: 'BAD', message: 'bad formula'},
          ];
        }
        return {response: 'compute', requestId: event.requestId, result};
      }
      case 'paste': {
        const text = READ(event.source);
        if (text.startsWith('paste-reuse')) {
          return {
            response: 'paste',
            requestId: event.requestId,
            result: {replacement: event.source, consumed: true},
          };
        }
        if (text.startsWith('paste-probe')) {
          const get = TRY_CALL('storage.get', {key: 'indent'});
          const set = TRY_CALL('storage.set', {key: 'indent', value: 9});
          return {
            response: 'paste',
            requestId: event.requestId,
            result: {
              replacement: WRITE(`${get.ok ? 'allowed' : 'denied'}:${set.ok ? 'allowed' : 'denied'}`),
              consumed: true,
            },
          };
        }
        return {
          response: 'paste',
          requestId: event.requestId,
          result: {replacement: WRITE(text.toUpperCase() + '-PASTED'), consumed: true},
        };
      }
      case 'action': {
        if (event.actionId === 'fail-plugin') throw new Error('action failed');
        if (event.actionId === 'leak-action') {
          WRITE('temporary');
          throw new Error('action failed');
        }
        if (event.actionId === 'copy-source') {
          return {
            response: 'action',
            requestId: event.requestId,
            result: {copied: event.source},
          };
        }
        if (event.actionId === 'copy-plugin') {
          const text = READ(event.source);
          return {
            response: 'action',
            requestId: event.requestId,
            result: {copied: WRITE(text + '!')},
          };
        }
        if (event.actionId === 'storage-action') {
          CALL('storage.get', {key: 'indent'});
          CALL('storage.set', {key: 'indent', value: 7});
          return {response: 'action', requestId: event.requestId, result: {message: 'stored'}};
        }
        if (event.actionId === 'storage-denied') {
          const probe = TRY_CALL('storage.set', {key: 'indent', value: 7});
          return {
            response: 'action',
            requestId: event.requestId,
            result: probe.ok ? {message: 'allowed'} : {message: 'denied'},
          };
        }
        return {response: 'action', requestId: event.requestId, result: {message: 'ok'}};
      }
      case 'dispose':
        return {};
    }
    throw new Error('unknown native event');
  },
};
"#;

const STRUCTURED_CONTEXT_SCRIPT: &str = r#"
const READ = h => __anywhereNativeRead(JSON.stringify(h));
const WRITE = t => JSON.parse(__anywhereNativeWrite(t));
const describe = context => {
  if (!context) return {typeId: null, value: null, text: null};
  return {
    typeId: context.typeId ?? null,
    value: context.value ?? null,
    text: context.text ? READ(context.text) : null,
  };
};

export default {
  async __anywhereDispatch(event) {
    switch (event.event) {
      case 'open':
      case 'contextChanged':
        return {
          response: event.event,
          requestId: event.requestId,
          result: {source: WRITE(JSON.stringify(describe(event.context)))},
        };
      case 'action':
        return {
          response: 'action',
          requestId: event.requestId,
          result: {message: 'ok'},
        };
      case 'dispose':
        return {};
    }
    throw new Error('unknown native event');
  },
};
"#;

fn native_package(
    id: &str,
    version: &str,
    permissions: Value,
    storage_keys: Value,
    resolvers: Value,
    commands: Value,
) -> VerifiedNativePackage {
    native_package_with_script(
        id,
        version,
        permissions,
        storage_keys,
        resolvers,
        commands,
        SCRIPT,
    )
}

fn native_package_with_script(
    id: &str,
    version: &str,
    permissions: Value,
    storage_keys: Value,
    resolvers: Value,
    commands: Value,
    script: &str,
) -> VerifiedNativePackage {
    let manifest = json!({
        "schemaVersion": 1,
        "id": id,
        "name": "Native Example",
        "version": version,
        "apiVersion": "1",
        "platforms": ["macos"],
        "entry": "bundle.mjs",
        "permissions": permissions,
        "storageKeys": storage_keys,
        "resolvers": resolvers,
        "commands": commands,
    });
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ("bundle.mjs", script.as_bytes().to_vec()),
    ] {
        zip.start_file(
            name,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    VerifiedNativePackage::read(Cursor::new(zip.finish().unwrap().into_inner())).unwrap()
}

fn native_package_archive(package: &VerifiedNativePackage) -> Vec<u8> {
    let mut archive = Cursor::new(Vec::new());
    package.write_archive(&mut archive).unwrap();
    archive.into_inner()
}

fn context_read(types: &[&str]) -> Value {
    json!({"name": "context.read", "types": types})
}

fn clipboard() -> Value {
    json!({"name": "clipboard.writeText"})
}

fn storage_permission(keys: &[&str]) -> Value {
    json!({"name": "storage.local", "keys": keys})
}

fn workspace_command() -> Value {
    json!({
        "id": "open",
        "title": "Native Workspace",
        "localizedTitles": {"en": "Native Workspace", "zh": "原生工作台"},
        "keywords": ["native"],
        "accepts": ["core.text"],
        "inputPolicy": "optional",
        "entrypoint": "open",
        "runtime": "workspace",
        "page": {
            "modes": [
                {"id": "plain", "title": "Plain", "prefix": ""},
                {"id": "query", "title": "Query", "prefix": "$"}
            ],
            "actions": [
                {"id": "copy-result", "title": "Copy Result", "kind": "copyResult"},
                {"id": "copy-plugin", "title": "Copy Plugin", "kind": "plugin"},
                {"id": "copy-source", "title": "Copy Source", "kind": "plugin"},
                {"id": "storage-action", "title": "Store", "kind": "plugin"},
                {"id": "storage-denied", "title": "Denied", "kind": "plugin"},
                {"id": "leak-action", "title": "Leak", "kind": "plugin"},
                {"id": "fail-plugin", "title": "Fail", "kind": "plugin"}
            ],
            "debounceMs": 50
        }
    })
}

fn background_command(id: &str) -> Value {
    json!({
        "id": id,
        "title": id,
        "accepts": ["core.text"],
        "inputPolicy": "required",
        "entrypoint": id,
        "runtime": "background"
    })
}

fn app_with(platform: Arc<TestPlatform>) -> (Arc<Application>, SessionId) {
    let app = Arc::new(Application::new(
        platform,
        ActionRegistry::default(),
        Box::<MemoryUsage>::default(),
        Vec::new(),
    ));
    app.configure_native_storage(ModuleStorageHost::memory().unwrap())
        .unwrap();
    let session = app.begin_activation().unwrap();
    (app, session)
}

fn store(app: &Application, root: &Path) -> NativePackageStore {
    NativePackageStore::open(root.join("native-store"), NativePlatform::Macos, app).unwrap()
}

fn test_env() -> (
    NativePackageStore,
    Arc<TestPlatform>,
    Arc<Application>,
    SessionId,
    tempfile::TempDir,
) {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform.clone());
    let store = store(&app, root.path());
    (store, platform, app, session, root)
}

fn approve(
    store: &mut NativePackageStore,
    app: &Application,
    root: &Path,
    name: &str,
    package: &VerifiedNativePackage,
) {
    let path = root.join(format!("{name}.awplugin"));
    package
        .write_archive(std::fs::File::create(&path).unwrap())
        .unwrap();
    let review = store.inspect(&path).unwrap();
    store.approve(app, &review.token).unwrap();
}

fn reference(app: &Application, id: &str, command: &str) -> NativePluginCommandRef {
    let action = app
        .resolver
        .base_registry()
        .get(&format!("native:{id}:{command}"))
        .cloned()
        .expect("native command action missing");
    let ActionExecutor::NativePlugin(reference) = &action.executor else {
        panic!("wrong native executor");
    };
    reference.clone()
}

fn text_context(session: SessionId, text: &str) -> ResolvedContext {
    let mut context = ResolvedContext::new(
        TEXT,
        ContextValue::Text(text.into()),
        ContextSource::SelectedText,
        "test",
    );
    context.session_id = session;
    context.revision = 0;
    context
}

fn blank_context(session: SessionId) -> ResolvedContext {
    let mut context = ResolvedContext::new(
        crate::features::tools::ENTRY_CONTEXT,
        ContextValue::Text(String::new().into()),
        ContextSource::ForegroundApplication,
        "core.launcher",
    );
    context.session_id = session;
    context.revision = 0;
    context
}

fn url_context(session: SessionId, text: &str) -> ResolvedContext {
    let mut context = ResolvedContext::new(
        "core.url",
        ContextValue::Url(url::Url::parse(text).unwrap()),
        ContextSource::SelectedText,
        "test",
    );
    context.session_id = session;
    context.revision = 0;
    context
}

fn workspace_package(id: &str, permissions: Value, commands: Value) -> VerifiedNativePackage {
    native_package(id, "1.0.0", permissions, json!([]), json!([]), commands)
}

fn start_background(
    app: &Application,
    command: &NativePluginCommandRef,
    context: &ResolvedContext,
    session: SessionId,
) -> Result<super::service::NativeExecution> {
    app.native_plugins
        .start_background(command, context, session, 0, "test.app", Arc::new(|| true))
}

fn start_workspace(
    app: &Application,
    command: &NativePluginCommandRef,
    context: &ResolvedContext,
    session: SessionId,
) -> Result<super::service::NativeExecution> {
    app.native_plugins
        .start_workspace(command, context, session, 0, "test.app", Arc::new(|| true))
}

fn open_test_workspace(
    app: &Application,
    id: &str,
    context: &ResolvedContext,
    session: SessionId,
) -> String {
    let execution = start_workspace(app, &reference(app, id, "open"), context, session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("workspace did not return the native route");
    };
    input
}

fn open_text_workspace(app: &Application, id: &str, text: &str, session: SessionId) -> String {
    open_test_workspace(app, id, &text_context(session, text), session)
}

fn workspace_input(app: &Application, input: &str) -> String {
    app.native_workspace_snapshot(input).unwrap().input
}

fn usage_count(app: &Application, action: &str) -> u32 {
    usage_count_for_context(app, action, TEXT)
}

fn usage_count_for_context(app: &Application, action: &str, context_type: &str) -> u32 {
    let snapshot = app.resolver.history.lock().unwrap().load_global().unwrap();
    crate::core::ranking::usage::lookup_usage(&snapshot, action, context_type).execute_count
}

fn structured_context_value(snapshot_input: &str) -> Value {
    serde_json::from_str(snapshot_input).expect("structured context description")
}

fn candidate_for(
    app: &Application,
    session: SessionId,
    action_id: &str,
) -> crate::core::search::candidate::Candidate {
    let registry = app.resolver.base_registry();
    let facts = SessionFacts::default();
    let engine = ActionSearch::new(
        &registry,
        &|_, _| UsageStats::default(),
        &facts,
        0,
        crate::features::context_semantic,
    );
    engine
        .search(&Query::parse(""), &[text_context(session, "hello")], &[])
        .candidates
        .into_iter()
        .find(|candidate| candidate.presentation.command_id.as_deref() == Some(action_id))
        .expect("native action candidate missing")
}

fn install_candidate(
    app: &Application,
    candidate: crate::core::search::candidate::Candidate,
) -> String {
    let id = candidate.presentation.id.clone();
    {
        let mut session = app.session().unwrap();
        session.execution.revision = Some(0);
        session.execution.action_catalog_version = Some(app.resolver.catalog.version());
        session
            .execution
            .candidates
            .insert(id.clone().into(), candidate);
    }
    id
}

#[test]
fn background_command_writes_once_and_only_records_usage_on_success() {
    let (mut store, platform, app, session, root) = test_env();
    let package = native_package(
        "dev.example.native",
        "1.0.0",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([]),
        json!([]),
        json!([
            background_command("copy"),
            background_command("copy-input"),
            background_command("fail")
        ]),
    );
    approve(&mut store, &app, root.path(), "background", &package);

    let copy = reference(&app, "dev.example.native", "copy");
    let context = text_context(session, "hello");
    let execution = start_background(&app, &copy, &context, session).unwrap();
    assert_eq!(execution.usage.as_ref().unwrap().context_type, TEXT);
    assert_eq!(execution.usage.as_ref().unwrap().source_app, "test.app");
    assert_eq!(platform.writes.lock().unwrap().as_slice(), ["HELLO"]);

    let copy_input = reference(&app, "dev.example.native", "copy-input");
    start_background(&app, &copy_input, &context, session).unwrap();
    assert_eq!(
        platform.writes.lock().unwrap().last().map(String::as_str),
        Some("hello")
    );

    platform.writes.lock().unwrap().clear();
    let fail = reference(&app, "dev.example.native", "fail");
    let error = start_background(&app, &fail, &context, session).unwrap_err();
    assert!(error.to_string().contains("SCRIPT_EXCEPTION") || !error.to_string().is_empty());
    assert!(platform.writes.lock().unwrap().is_empty());

    // An unprivileged package cannot write clipboard even if the script asks.
    let denied = native_package(
        "dev.example.denied",
        "1.0.0",
        json!([context_read(&["core.text"])]),
        json!([]),
        json!([]),
        json!([background_command("copy")]),
    );
    approve(&mut store, &app, root.path(), "denied", &denied);
    let denied_ref = reference(&app, "dev.example.denied", "copy");
    assert!(start_background(&app, &denied_ref, &context, session).is_err());
    assert!(platform.writes.lock().unwrap().is_empty());
}

#[test]
fn https_requires_grant_and_rejects_wrong_domain_before_start() {
    let root = tempfile::tempdir().unwrap();
    let (app, session) = app_with(Arc::new(TestPlatform::default()));
    let mut store = store(&app, root.path());
    for (id, allowed) in [("dev.example.online", true), ("dev.example.offline", false)] {
        let mut permissions = vec![context_read(&["core.text"])];
        if allowed {
            permissions.push(json!({"name":"network.https","domains":["api.example.org"]}));
        }
        let package = native_package(
            id,
            "1.0.0",
            json!(permissions),
            json!([]),
            json!([]),
            json!([background_command("https")]),
        );
        approve(&mut store, &app, root.path(), id, &package);
        let result = start_background(
            &app,
            &reference(&app, id, "https"),
            &text_context(session, "test"),
            session,
        );
        assert_eq!(result.is_ok(), allowed);
    }
}

#[test]
fn native_command_storage_permission_is_manifest_scoped() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform);
    let storage = ModuleStorageHost::memory().unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let mut store = store(&app, root.path());
    let allowed = native_package(
        "dev.example.storage",
        "1.0.0",
        json!([
            context_read(&["core.text"]),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([background_command("storage"), background_command("clear")]),
    );
    approve(&mut store, &app, root.path(), "storage-allowed", &allowed);
    let source = store.source_id("dev.example.storage").unwrap();
    let namespace = storage_namespace("dev.example.storage", &source);
    let context = text_context(session, "hello");
    start_background(
        &app,
        &reference(&app, "dev.example.storage", "storage"),
        &context,
        session,
    )
    .unwrap();
    let bound = app
        .resolver
        .catalog
        .registry()
        .get("native:dev.example.storage:storage")
        .is_some();
    assert!(bound);
    assert_eq!(
        storage
            .bind_with_quota(&namespace, 64 * 1024, 16)
            .unwrap()
            .get("indent")
            .unwrap(),
        Some(b"4".to_vec())
    );

    start_background(
        &app,
        &reference(&app, "dev.example.storage", "clear"),
        &context,
        session,
    )
    .unwrap();
    assert!(storage
        .bind_with_quota(&namespace, 64 * 1024, 16)
        .unwrap()
        .get("indent")
        .unwrap()
        .is_none());

    let denied = native_package(
        "dev.example.storage-denied",
        "1.0.0",
        json!([context_read(&["core.text"])]),
        json!([]),
        json!([]),
        json!([background_command("storage")]),
    );
    approve(&mut store, &app, root.path(), "storage-denied", &denied);
    assert!(start_background(
        &app,
        &reference(&app, "dev.example.storage-denied", "storage"),
        &context,
        session
    )
    .is_err());
}

#[test]
fn workspace_indentation_persists_for_declared_key_and_shares_background_preference() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform.clone());
    let storage = ModuleStorageHost::memory().unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let mut store = store(&app, root.path());
    let package = native_package(
        "dev.example.indent",
        "1.0.0",
        json!([
            context_read(&["core.text"]),
            clipboard(),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([workspace_command(), background_command("read-indent")]),
    );
    approve(&mut store, &app, root.path(), "indent", &package);
    let source = store.source_id("dev.example.indent").unwrap();
    let namespace = storage_namespace("dev.example.indent", &source);
    let context = text_context(session, "hello");
    let open = reference(&app, "dev.example.indent", "open");
    let execution = start_workspace(&app, &open, &context, session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("workspace did not return the native route");
    };
    assert_eq!(
        app.native_workspace_snapshot(&input).unwrap().indentation,
        2
    );

    app.native_workspace_set_indentation(&input, 4).unwrap();
    let bound = storage.bind_with_quota(&namespace, 64 * 1024, 16).unwrap();
    assert_eq!(bound.get("indent").unwrap(), Some(b"4".to_vec()));

    start_background(
        &app,
        &reference(&app, "dev.example.indent", "read-indent"),
        &context,
        session,
    )
    .unwrap();
    assert_eq!(platform.writes.lock().unwrap().as_slice(), ["4"]);

    let execution = start_workspace(&app, &open, &context, session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("workspace did not return the native route");
    };
    assert_eq!(
        app.native_workspace_snapshot(&input).unwrap().indentation,
        4
    );

    let plain = workspace_package(
        "dev.example.indent-plain",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "indent-plain", &plain);
    let plain_source = store.source_id("dev.example.indent-plain").unwrap();
    let plain_namespace = storage_namespace("dev.example.indent-plain", &plain_source);
    let open = reference(&app, "dev.example.indent-plain", "open");
    let execution = start_workspace(&app, &open, &context, session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("workspace did not return the native route");
    };
    app.native_workspace_set_indentation(&input, 4).unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input).unwrap().indentation,
        4
    );
    assert!(storage
        .bind_with_quota(&plain_namespace, 64 * 1024, 16)
        .unwrap()
        .get("indent")
        .unwrap()
        .is_none());
}

#[test]
fn package_approval_disable_uninstall_and_rollback_revoke_workspaces() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform);
    let storage = ModuleStorageHost::memory().unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let mut store = store(&app, root.path());
    let v1 = native_package(
        "dev.example.native",
        "1.0.0",
        json!([
            context_read(&["core.text"]),
            clipboard(),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "v1", &v1);
    let source = store.source_id("dev.example.native").unwrap();
    let namespace = storage_namespace("dev.example.native", &source);
    let bound = storage.bind_with_quota(&namespace, 64 * 1024, 16).unwrap();
    bound.put("indent", b"4").unwrap();

    let open = reference(&app, "dev.example.native", "open");
    let execution = start_workspace(&app, &open, &text_context(session, "hello"), session).unwrap();
    let HostView::NativeTool { id, input } = execution.view.unwrap() else {
        panic!("workspace did not return the native route");
    };
    assert_eq!(id, NATIVE_WORKSPACE_ROUTE);
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.input, "HELLO");
    assert_eq!(snapshot.indentation, 4);
    assert_eq!(snapshot.command_title, "Native Workspace");
    assert_eq!(snapshot.page.modes.len(), 2);
    assert_eq!(snapshot.formulas.get("plain").map(String::as_str), Some(""));
    assert!(!snapshot.can_copy_result);

    store
        .set_enabled(&app, "dev.example.native", false)
        .unwrap();
    assert!(app.native_workspace_snapshot(&input).is_err());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.native:open")
        .is_none());
    store.set_enabled(&app, "dev.example.native", true).unwrap();
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.native:open")
        .is_some());
    assert!(app.native_workspace_snapshot(&input).is_err());

    let v2 = native_package(
        "dev.example.native",
        "2.0.0",
        json!([
            context_read(&["core.text"]),
            clipboard(),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "v2", &v2);
    assert!(store
        .statuses()
        .iter()
        .any(|status| status.id == "dev.example.native" && status.rollback));
    store.rollback(&app, "dev.example.native").unwrap();
    assert_eq!(
        store
            .statuses()
            .iter()
            .find(|status| status.id == "dev.example.native")
            .unwrap()
            .version,
        "1.0.0"
    );

    store.uninstall(&app, "dev.example.native").unwrap();
    assert!(bound.get("indent").unwrap().is_none());
    assert!(store.statuses().is_empty());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.native:open")
        .is_none());
}

#[test]
fn workspace_events_keep_versions_actions_and_suspension() {
    let (mut store, platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.native",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "workspace", &package);
    let open = reference(&app, "dev.example.native", "open");
    let execution = start_workspace(&app, &open, &text_context(session, "hello"), session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("missing native workspace view");
    };
    let initial = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(initial.output, None);
    assert!(!initial.can_copy_result);

    let compute = app
        .native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    assert_eq!(
        compute,
        ComputeOutcome::Applied {
            formatted: true,
            has_output: true
        }
    );
    let computed = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(computed.output.as_deref(), Some("HELLO"));
    assert_eq!(computed.count, Some(1));
    assert!(computed.can_copy_result);

    app.native_workspace_set_formula(&input, "bad").unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let diagnostic = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(diagnostic.output.as_deref(), Some("HELLO"));
    assert_eq!(diagnostic.diagnostics.len(), 1);
    assert_eq!(
        diagnostic.formulas.get("plain").map(String::as_str),
        Some("bad")
    );

    let before = platform.writes.lock().unwrap().len();
    let copy = app.native_workspace_action(&input, "copy-result").unwrap();
    assert!(copy.clipboard_written);
    assert_eq!(platform.writes.lock().unwrap().len(), before + 1);
    assert_eq!(platform.writes.lock().unwrap().last().unwrap(), "HELLO");
    assert_eq!(usage_count(&app, "native:dev.example.native:open"), 1);

    let plugin_copy = app.native_workspace_action(&input, "copy-plugin").unwrap();
    assert!(plugin_copy.clipboard_written);
    assert_eq!(platform.writes.lock().unwrap().last().unwrap(), "HELLO!");
    assert_eq!(usage_count(&app, "native:dev.example.native:open"), 2);

    assert!(app.native_workspace_action(&input, "fail-plugin").is_err());
    let failed = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(failed.busy_action_id, None);
    assert_eq!(platform.writes.lock().unwrap().len(), before + 2);
    assert_eq!(usage_count(&app, "native:dev.example.native:open"), 2);

    app.native_workspace_set_mode(&input, "query").unwrap();
    app.native_workspace_set_formula(&input, "$.x").unwrap();
    app.native_workspace_set_mode(&input, "plain").unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .formulas
            .get("query")
            .map(String::as_str),
        Some("$.x")
    );

    app.native_workspace_edit(&input, "draft-main", {
        let mut selection = DiagnosticSelection::zero();
        selection.end = 10;
        selection
    })
    .unwrap();
    let edited = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(edited.input, "draft-main");
    assert_eq!(edited.output, None);
    assert!(!edited.can_copy_result);
    assert_eq!(usage_count(&app, "native:dev.example.native:open"), 2);

    let (child, child_snapshot) = app.native_workspace_tool_window(&input).unwrap();
    assert_ne!(child_snapshot.session_id, session);
    assert_eq!(child_snapshot.input, "DRAFT-MAIN");
    assert_ne!(child_snapshot.page_id, edited.page_id);
    child
        .native_workspace_edit(&child_snapshot.invocation_id, "child-only", {
            let mut selection = DiagnosticSelection::zero();
            selection.end = 10;
            selection
        })
        .unwrap();
    assert_eq!(workspace_input(&app, &input), "draft-main");
    child.native_workspace_dispose(&child_snapshot.invocation_id);
    assert!(app.native_workspace_snapshot(&input).is_ok());

    let paste = app
        .native_workspace_paste(&input, "ignored", DiagnosticSelection::zero(), true)
        .unwrap();
    assert!(matches!(paste, PasteOutcome::Applied { .. }));
    assert_eq!(workspace_input(&app, &input), "IGNORED-PASTED");

    let old_generation = app.native_workspace_snapshot(&input).unwrap().generation;
    app.native_plugins.suspend_session(session);
    assert!(app.native_workspace_snapshot(&input).is_err());
    assert_eq!(app.native_plugins.resume_session(session).unwrap(), 1);
    let restored = app.native_workspace_snapshot(&input).unwrap();
    assert!(restored.generation > old_generation);
    assert_eq!(restored.input, "IGNORED-PASTED");
    assert_eq!(restored.output, None);
    app.native_plugins.expire_session(session);
    assert!(app.native_workspace_snapshot(&input).is_err());
}

struct DiagnosticSelection;
impl DiagnosticSelection {
    fn zero() -> anywhere_protocol::native_bridge::NativeSelection {
        anywhere_protocol::native_bridge::NativeSelection {
            start: 0,
            end: 0,
            direction: anywhere_protocol::native_bridge::NativeSelectionDirection::None,
        }
    }
}

#[test]
fn compute_reply_racing_with_edit_is_discarded() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.native",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "race", &package);
    let open = reference(&app, "dev.example.native", "open");
    let execution = start_workspace(&app, &open, &text_context(session, "hello"), session).unwrap();
    let HostView::NativeTool { input, .. } = execution.view.unwrap() else {
        panic!("missing workspace");
    };
    let broker = app.native_plugins.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let current: super::NativeCurrent = Arc::new({
        let broker = broker.clone();
        let input = input.clone();
        move || {
            // The second check happens after the compute request token was
            // captured and before QuickJS executes it.
            if calls.fetch_add(1, Ordering::AcqRel) == 1 {
                broker
                    .workspace_edit(&input, "edited", DiagnosticSelection::zero())
                    .unwrap();
            }
            true
        }
    });
    let error = broker
        .workspace_compute(&input, ComputeTrigger::Manual, current)
        .unwrap_err();
    assert!(error.to_string().contains("CANCELLED"), "{error:#}");
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.input, "edited");
    assert_eq!(snapshot.output, None);
}

#[test]
fn application_execute_routes_background_and_workspace_without_webview() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (mut store, platform, app, session, root) = test_env();
        let package = workspace_package(
            "dev.example.native",
            json!([context_read(&["core.text"]), clipboard()]),
            json!([background_command("copy"), workspace_command()]),
        );
        approve(&mut store, &app, root.path(), "execute", &package);

        let candidate = candidate_for(&app, session, "native:dev.example.native:copy");
        let id = install_candidate(&app, candidate);
        let result = app.execute(session, 0, id).await.unwrap();
        assert_eq!(result.status, ActionStatus::Succeeded);
        assert!(result.close_window);
        assert_eq!(platform.writes.lock().unwrap().as_slice(), ["HELLO"]);
        assert_eq!(usage_count(&app, "native:dev.example.native:copy"), 1);

        let candidate = candidate_for(&app, session, "native:dev.example.native:open");
        let id = install_candidate(&app, candidate);
        let result = app.execute(session, 0, id).await.unwrap();
        assert_eq!(result.status, ActionStatus::Succeeded);
        let Some(HostView::NativeTool { id, input }) = result.view else {
            panic!("workspace did not return a native route");
        };
        assert_eq!(id, NATIVE_WORKSPACE_ROUTE);
        assert!(app.native_workspace_snapshot(&input).is_ok());
        assert_eq!(usage_count(&app, "native:dev.example.native:open"), 1);

        platform.fail_copy.store(true, Ordering::Release);
        platform.writes.lock().unwrap().clear();
        let candidate = candidate_for(&app, session, "native:dev.example.native:copy");
        let id = install_candidate(&app, candidate);
        let result = app.execute(session, 0, id).await.unwrap();
        assert_eq!(result.status, ActionStatus::Failed);
        assert!(platform.writes.lock().unwrap().is_empty());
        assert_eq!(usage_count(&app, "native:dev.example.native:copy"), 1);
    });
}

#[tokio::test]
async fn resolver_contributes_namespaced_context_without_side_effects() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = native_package(
        "dev.example.native",
        "1.0.0",
        json!([
            context_read(&["core.text", "plugin.dev.example.native.json"]),
            clipboard(),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([
            {
                "id": "json",
                "accepts": ["core.text"],
                "produces": ["plugin.dev.example.native.json"]
            },
            {
                "id": "blocked",
                "accepts": ["core.text"],
                "produces": ["plugin.dev.example.native.json"]
            }
        ]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "resolver", &package);
    let (json, blocked) = {
        let providers = app.resolver.catalog.providers().unwrap();
        let json = providers
            .providers()
            .iter()
            .find(|provider| provider.descriptor().id == "native.dev.example.native.json")
            .cloned()
            .unwrap();
        let blocked = providers
            .providers()
            .iter()
            .find(|provider| provider.descriptor().id == "native.dev.example.native.blocked")
            .cloned()
            .unwrap();
        (json, blocked)
    };
    let input = text_context(session, "hello");
    let execution = ExecutionContext::detached(session, 0);
    let resolved = json.resolve(&input, &execution).await.unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].type_id, "plugin.dev.example.native.json");
    let ContextValue::Extension(raw) = &resolved[0].value else {
        panic!("expected extension context");
    };
    let value: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(value["text"], "hello");
    assert_eq!(value["ok"], true);
    assert!(blocked.resolve(&input, &execution).await.is_err());
}

#[test]
fn workspace_requests_retain_committed_handles_and_release_transients() {
    let (mut store, platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.ownership",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "ownership", &package);

    let input = open_text_workspace(&app, "dev.example.ownership", "hello", session);
    assert_eq!(workspace_input(&app, &input), "HELLO");
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );

    app.native_workspace_set_formula(&input, "reuse-input")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.output.as_deref(), Some("HELLO"));
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    app.native_workspace_set_formula(&input, "leak").unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    app.native_workspace_set_formula(&input, "explode").unwrap();
    assert!(app
        .native_workspace_compute(&input, ComputeTrigger::Manual)
        .is_err());
    assert_eq!(app.native_workspace_snapshot(&input).unwrap().output, None);
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );

    app.native_workspace_set_formula(&input, "ok").unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let copy_source = app.native_workspace_action(&input, "copy-source").unwrap();
    assert!(copy_source.clipboard_written);
    assert_eq!(
        platform.writes.lock().unwrap().last().map(String::as_str),
        Some("HELLO")
    );
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    assert!(app.native_workspace_action(&input, "leak-action").is_err());
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    let copy_plugin = app.native_workspace_action(&input, "copy-plugin").unwrap();
    assert!(copy_plugin.clipboard_written);
    assert_eq!(
        platform.writes.lock().unwrap().last().map(String::as_str),
        Some("HELLO!")
    );
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    let outcome = app
        .native_workspace_paste(&input, "paste-reuse", DiagnosticSelection::zero(), true)
        .unwrap();
    assert!(matches!(outcome, PasteOutcome::Applied { .. }));
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.input, "paste-reuse");
    assert_eq!(snapshot.output, None);
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );

    let input_context = open_text_workspace(&app, "dev.example.ownership", "hello", session);
    assert!(app
        .native_workspace_context_changed(&input_context, &text_context(session, "ctx-reuse"))
        .unwrap());
    assert_eq!(workspace_input(&app, &input_context), "ctx-reuse");
    assert_eq!(
        app.native_plugins
            .workspace_buffer_stats(&input_context)
            .unwrap(),
        (0, 0)
    );

    let reused_open = open_text_workspace(&app, "dev.example.ownership", "open-reuse", session);
    assert_eq!(workspace_input(&app, &reused_open), "open-reuse");
    assert_eq!(
        app.native_plugins
            .workspace_buffer_stats(&reused_open)
            .unwrap(),
        (0, 0)
    );
}

#[test]
fn workspace_syncs_live_committed_context_without_overwriting_edits() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.context-sync",
        json!([context_read(&["core.text"])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "context-sync", &package);

    let input = open_text_workspace(&app, "dev.example.context-sync", "startup", session);
    assert_eq!(workspace_input(&app, &input), "STARTUP");

    app.session().unwrap().resolution.committed_contexts = vec![text_context(session, "updated")];
    let snapshot = app.native_workspace_sync_context(&input).unwrap().unwrap();
    assert_eq!(snapshot.input, "UPDATED");
    assert!(app.native_workspace_sync_context(&input).unwrap().is_none());

    app.native_workspace_edit(&input, "mine", DiagnosticSelection::zero())
        .unwrap();
    app.session().unwrap().resolution.committed_contexts =
        vec![text_context(session, "replacement")];
    assert!(app.native_workspace_sync_context(&input).unwrap().is_none());
    assert_eq!(workspace_input(&app, &input), "mine");
}

#[test]
fn storage_access_matrix_is_enforced_per_event() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform.clone());
    let storage = ModuleStorageHost::memory().unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let mut store = store(&app, root.path());
    let package = native_package(
        "dev.example.matrix",
        "1.0.0",
        json!([
            context_read(&["core.text"]),
            clipboard(),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([
            workspace_command(),
            background_command("read-indent"),
            background_command("storage")
        ]),
    );
    approve(&mut store, &app, root.path(), "matrix", &package);
    let source = store.source_id("dev.example.matrix").unwrap();
    let namespace = storage_namespace("dev.example.matrix", &source);
    let bound = storage.bind_with_quota(&namespace, 64 * 1024, 16).unwrap();
    bound.put("indent", b"4").unwrap();
    let storage_ref = reference(&app, "dev.example.matrix", "storage");
    let context = text_context(session, "hello");

    let input_read = open_text_workspace(&app, "dev.example.matrix", "open-read:hello", session);
    assert_eq!(workspace_input(&app, &input_read), "open-read:hello:4");
    let input_context = open_test_workspace(&app, "dev.example.matrix", &context, session);
    assert!(app
        .native_workspace_context_changed(&input_context, &text_context(session, "open-read:ctx"),)
        .unwrap());
    assert_eq!(workspace_input(&app, &input_context), "open-read:ctx:4");
    let input_write = open_text_workspace(&app, "dev.example.matrix", "open-write:hello", session);
    let open_denied = workspace_input(&app, &input_write);
    assert!(open_denied.contains("PERMISSION_DENIED"), "{open_denied}");
    assert_eq!(bound.get("indent").unwrap(), Some(b"4".to_vec()));

    let input = open_test_workspace(&app, "dev.example.matrix", &context, session);
    app.native_workspace_set_formula(&input, "storage-read")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .output
            .as_deref(),
        Some("4")
    );

    app.native_workspace_set_formula(&input, "storage-write")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Automatic)
        .unwrap();
    let computed = app.native_workspace_snapshot(&input).unwrap();
    assert!(
        computed
            .output
            .as_deref()
            .is_some_and(|text| text.contains("PERMISSION_DENIED")),
        "{:?}",
        computed.output
    );
    assert_eq!(computed.diagnostics.len(), 1);
    assert_eq!(bound.get("indent").unwrap(), Some(b"4".to_vec()));

    let outcome = app
        .native_workspace_paste(&input, "paste-probe", DiagnosticSelection::zero(), true)
        .unwrap();
    assert!(matches!(outcome, PasteOutcome::Applied { .. }));
    assert_eq!(workspace_input(&app, &input), "denied:denied");
    assert_eq!(bound.get("indent").unwrap(), Some(b"4".to_vec()));

    app.native_workspace_action(&input, "storage-action")
        .unwrap();
    assert_eq!(bound.get("indent").unwrap(), Some(b"7".to_vec()));

    store
        .set_enabled(&app, "dev.example.matrix", false)
        .unwrap();
    assert!(app
        .native_workspace_action(&input, "storage-action")
        .is_err());
    assert!(app.native_workspace_set_indentation(&input, 2).is_err());
    assert!(start_background(&app, &storage_ref, &context, session).is_err());
    assert_eq!(bound.get("indent").unwrap(), Some(b"7".to_vec()));

    store.set_enabled(&app, "dev.example.matrix", true).unwrap();
    let read_indent = reference(&app, "dev.example.matrix", "read-indent");
    start_background(&app, &read_indent, &context, session).unwrap();
    assert_eq!(
        platform.writes.lock().unwrap().last().map(String::as_str),
        Some("7")
    );
    let write_indent = reference(&app, "dev.example.matrix", "storage");
    start_background(&app, &write_indent, &context, session).unwrap();
    assert_eq!(bound.get("indent").unwrap(), Some(b"4".to_vec()));

    let plain = workspace_package(
        "dev.example.matrix-plain",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "matrix-plain", &plain);
    let plain_input = open_test_workspace(&app, "dev.example.matrix-plain", &context, session);
    let execution = app
        .native_workspace_action(&plain_input, "storage-denied")
        .unwrap();
    assert_eq!(execution.message.as_deref(), Some("denied"));
    assert!(!execution.clipboard_written);
}

#[cfg(unix)]
#[test]
fn uninstall_storage_cleanup_failure_commits_and_retries_pending_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, _session) = app_with(platform);
    let data = root.path().join("module-storage");
    std::fs::create_dir_all(&data).unwrap();
    let storage = ModuleStorageHost::open(&data.join("modules.sqlite3")).unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let location = root.path().join("native-store");
    let mut store = store(&app, root.path());
    let package = workspace_package(
        "dev.example.retry",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "retry", &package);
    let source = store.source_id("dev.example.retry").unwrap();
    let namespace = storage_namespace("dev.example.retry", &source);
    storage
        .bind_with_quota(&namespace, 64 * 1024, 16)
        .unwrap()
        .put("indent", b"4")
        .unwrap();

    std::fs::rename(&data, root.path().join("module-storage-moved")).unwrap();
    storage.reopen().unwrap_err();
    store.uninstall(&app, "dev.example.retry").unwrap();
    assert!(store.statuses().is_empty());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.retry:open")
        .is_none());
    let (_, ledger) = crate::persistence::native_packages::NativePackageRepository::open(
        location.clone(),
        std::collections::BTreeSet::new(),
    )
    .unwrap();
    assert!(ledger.receipts.is_empty());
    assert!(ledger.pending_storage_cleanups.contains(&namespace));

    let moved = root.path().join("module-storage-moved");
    std::fs::rename(&moved, &data).unwrap();
    let healthy = ModuleStorageHost::open(&data.join("modules.sqlite3")).unwrap();
    app.configure_native_storage(healthy.clone()).unwrap();
    let reopened = NativePackageStore::open(location.clone(), NativePlatform::Macos, &app).unwrap();
    assert!(reopened.statuses().is_empty());
    drop(reopened);
    let (_, ledger) = crate::persistence::native_packages::NativePackageRepository::open(
        location,
        std::collections::BTreeSet::new(),
    )
    .unwrap();
    assert!(ledger.pending_storage_cleanups.is_empty());
    assert_eq!(
        healthy
            .bind_with_quota(&namespace, 64 * 1024, 16)
            .unwrap()
            .get("indent")
            .unwrap(),
        None
    );
}

#[test]
fn corrupt_third_party_entry_is_isolated_and_builtin_still_executes() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform);
    let location = root.path().join("native-store");
    let builtin = workspace_package(
        "dev.zz.builtin",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    let builtin_archive = native_package_archive(&builtin);
    let builtins = [builtin_archive.as_slice()];
    let mut store = NativePackageStore::open_with_builtins(
        location.clone(),
        NativePlatform::Macos,
        &builtins,
        &app,
    )
    .unwrap();
    let corrupt = workspace_package(
        "dev.aa.corrupt",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "corrupt", &corrupt);
    std::fs::write(
        location
            .join(corrupt.digest())
            .join("assets")
            .join("bundle.mjs"),
        b"corrupt",
    )
    .unwrap();
    drop(store);

    let store =
        NativePackageStore::open_with_builtins(location, NativePlatform::Macos, &builtins, &app)
            .unwrap();
    let statuses = store.statuses();
    let builtin_status = statuses
        .iter()
        .find(|status| status.id == "dev.zz.builtin")
        .unwrap();
    assert!(builtin_status.builtin);
    assert!(builtin_status.enabled);
    assert!(builtin_status.available);
    let corrupt_status = statuses
        .iter()
        .find(|status| status.id == "dev.aa.corrupt")
        .unwrap();
    assert!(corrupt_status.enabled);
    assert!(!corrupt_status.available);
    assert!(store.resource(corrupt.digest(), "bundle.mjs").is_err());
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.aa.corrupt:open")
        .is_none());

    let input = open_text_workspace(&app, "dev.zz.builtin", "hello", session);
    assert_eq!(workspace_input(&app, &input), "HELLO");
}

#[test]
fn corrupt_extracted_builtin_cache_is_repaired_from_embedded_archive() {
    let root = tempfile::tempdir().unwrap();
    let location = root.path().join("native-store");
    let builtin = workspace_package(
        "dev.zz.builtin",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    let builtin_archive = native_package_archive(&builtin);
    let invalid_archive: &[u8] = b"not a native package";
    let builtins: [&[u8]; 2] = [invalid_archive, builtin_archive.as_slice()];
    let first_platform = Arc::new(TestPlatform::default());
    let (first_app, _) = app_with(first_platform);
    let first = NativePackageStore::open_with_builtins(
        location.clone(),
        NativePlatform::Macos,
        &builtins,
        &first_app,
    )
    .unwrap();
    assert_eq!(
        first.resource(builtin.digest(), "bundle.mjs").unwrap(),
        SCRIPT.as_bytes()
    );
    drop(first);

    let cache = location.join(builtin.digest());
    std::fs::write(cache.join("package.awplugin"), b"corrupt").unwrap();
    std::fs::write(cache.join("assets").join("bundle.mjs"), b"corrupt").unwrap();

    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform);
    let repaired =
        NativePackageStore::open_with_builtins(location, NativePlatform::Macos, &builtins, &app)
            .unwrap();
    let status = repaired
        .statuses()
        .into_iter()
        .find(|status| status.id == "dev.zz.builtin")
        .unwrap();
    assert!(status.builtin);
    assert!(status.available);
    assert_eq!(
        std::fs::read(cache.join("package.awplugin")).unwrap(),
        builtin_archive
    );
    assert_eq!(
        repaired.resource(builtin.digest(), "bundle.mjs").unwrap(),
        SCRIPT.as_bytes()
    );

    let input = open_text_workspace(&app, "dev.zz.builtin", "hello", session);
    assert_eq!(workspace_input(&app, &input), "HELLO");
}

#[test]
fn disabled_rollback_rejects_broken_target_without_side_effects() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, _) = app_with(platform);
    let location = root.path().join("native-store");
    let mut store =
        NativePackageStore::open(location.clone(), NativePlatform::Macos, &app).unwrap();
    let first = workspace_package(
        "dev.example.rollback",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "first", &first);
    let second = native_package(
        "dev.example.rollback",
        "2.0.0",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([]),
        json!([]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "second", &second);
    store
        .set_enabled(&app, "dev.example.rollback", false)
        .unwrap();

    let statuses = store.statuses();
    let ledger = location.join("receipts.json");
    let ledger_bytes = std::fs::read(&ledger).unwrap();
    let catalog_version = app.resolver.catalog.version();
    let broken_entry = location
        .join(first.digest())
        .join("assets")
        .join("bundle.mjs");
    std::fs::write(&broken_entry, b"corrupt").unwrap();

    let error = store.rollback(&app, "dev.example.rollback").unwrap_err();
    assert!(
        format!("{error:#}").contains("native plugin resource changed"),
        "{error:#}"
    );
    assert_eq!(std::fs::read(&ledger).unwrap(), ledger_bytes);
    assert_eq!(store.statuses(), statuses);
    assert_eq!(app.resolver.catalog.version(), catalog_version);
    assert_eq!(std::fs::read(&broken_entry).unwrap(), b"corrupt");
    assert!(app
        .resolver
        .base_registry()
        .get("native:dev.example.rollback:open")
        .is_none());

    std::fs::write(&broken_entry, SCRIPT.as_bytes()).unwrap();
    store.rollback(&app, "dev.example.rollback").unwrap();
    let status = store
        .statuses()
        .into_iter()
        .find(|status| status.id == "dev.example.rollback")
        .unwrap();
    assert_eq!(status.version, "1.0.0");
    assert!(!status.enabled);
    assert!(status.available);
    assert!(status.rollback);
}

#[test]
fn duplicate_context_during_compute_does_not_cancel_it() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.wait",
        json!([context_read(&["core.text"])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "wait", &package);
    let input = open_text_workspace(&app, "dev.example.wait", "hello", session);
    app.native_workspace_set_formula(&input, "wait").unwrap();

    let started = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let current: super::NativeCurrent = Arc::new({
        let started = started.clone();
        let calls = calls.clone();
        move || {
            if calls.fetch_add(1, Ordering::AcqRel) >= 1 {
                let (entered, wake) = &*started;
                *entered.lock().unwrap() = true;
                wake.notify_all();
            }
            true
        }
    });
    let compute_app = app.clone();
    let compute_input = input.clone();
    let compute = std::thread::spawn(move || {
        compute_app.native_plugins.workspace_compute(
            &compute_input,
            ComputeTrigger::Manual,
            current,
        )
    });
    {
        let (entered, wake) = &*started;
        let mut entered = entered.lock().unwrap();
        while !*entered {
            entered = wake.wait(entered).unwrap();
        }
    }
    for _ in 0..8 {
        assert!(!app
            .native_workspace_context_changed(&input, &text_context(session, "hello"))
            .unwrap());
    }
    let outcome = compute.join().unwrap().unwrap();
    assert!(matches!(outcome, ComputeOutcome::Applied { .. }));
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.input, "HELLO");
    assert_eq!(snapshot.output.as_deref(), Some("HELLO"));
}

#[test]
fn workspace_syncs_url_context_using_the_same_text_projection_as_startup() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!(["core.url"]);
    let package = native_package(
        "dev.example.url-sync",
        "1.0.0",
        json!([context_read(&["core.url"])]),
        json!([]),
        json!([]),
        json!([command]),
    );
    approve(&mut store, &app, root.path(), "url-sync", &package);

    let startup = url_context(session, "https://startup.example/path");
    let ContextValue::Url(startup_url) = &startup.value else {
        panic!("URL context expected");
    };
    let startup_text = startup_url.as_str().to_uppercase();
    let input = open_test_workspace(&app, "dev.example.url-sync", &startup, session);
    assert_eq!(workspace_input(&app, &input), startup_text);

    let updated = url_context(session, "https://updated.example/path");
    let ContextValue::Url(updated_url) = &updated.value else {
        panic!("URL context expected");
    };
    let updated_text = updated_url.as_str().to_uppercase();
    app.session().unwrap().resolution.committed_contexts = vec![updated];
    let snapshot = app.native_workspace_sync_context(&input).unwrap().unwrap();
    assert_eq!(snapshot.input, updated_text);
    assert!(app.native_workspace_sync_context(&input).unwrap().is_none());

    app.native_workspace_edit(&input, "mine", DiagnosticSelection::zero())
        .unwrap();
    app.session().unwrap().resolution.committed_contexts =
        vec![url_context(session, "https://replacement.example/path")];
    assert!(app.native_workspace_sync_context(&input).unwrap().is_none());
    assert_eq!(workspace_input(&app, &input), "mine");
}

#[test]
fn input_policies_control_action_registration_and_execution_admission() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut global = background_command("global");
    global["accepts"] = json!([]);
    global["inputPolicy"] = json!("none");
    let mut optional = background_command("optional");
    optional["inputPolicy"] = json!("optional");
    let required = background_command("required");
    let package = workspace_package(
        "dev.example.input-policy",
        json!([context_read(&["core.text", "core.url"]), clipboard()]),
        json!([workspace_command(), global, optional, required]),
    );
    approve(&mut store, &app, root.path(), "input-policy", &package);

    let status = store
        .statuses()
        .into_iter()
        .find(|status| status.id == "dev.example.input-policy")
        .unwrap();
    assert_eq!(
        status.open_action_id.as_deref(),
        Some("native:dev.example.input-policy:open")
    );

    let registry = app.resolver.base_registry();
    let blank = blank_context(session);
    let text = text_context(session, "hello");
    for command in ["open", "global", "optional"] {
        assert!(
            registry
                .get(&format!("native:dev.example.input-policy:{command}"))
                .unwrap()
                .matches(&blank),
            "{command} should accept blank input"
        );
    }
    assert!(!registry
        .get("native:dev.example.input-policy:required")
        .unwrap()
        .matches(&blank));
    for command in ["open", "optional", "required"] {
        assert!(
            registry
                .get(&format!("native:dev.example.input-policy:{command}"))
                .unwrap()
                .matches(&text),
            "{command} should accept text input"
        );
    }
    assert!(!registry
        .get("native:dev.example.input-policy:global")
        .unwrap()
        .matches(&text));
    assert_eq!(
        reference(&app, "dev.example.input-policy", "open").input_policy,
        NativeInputPolicy::Optional
    );
    assert_eq!(
        reference(&app, "dev.example.input-policy", "global").input_policy,
        NativeInputPolicy::None
    );
    assert_eq!(
        reference(&app, "dev.example.input-policy", "optional").input_policy,
        NativeInputPolicy::Optional
    );
    assert_eq!(
        reference(&app, "dev.example.input-policy", "required").input_policy,
        NativeInputPolicy::Required
    );

    let background = |command, context| {
        start_background(
            &app,
            &reference(&app, "dev.example.input-policy", command),
            context,
            session,
        )
    };
    assert!(background("global", &blank).is_ok());
    assert!(background("global", &text).is_err());
    assert!(background("optional", &blank).is_ok());
    assert!(background("optional", &text).is_ok());
    let url = url_context(session, "https://example.test/path");
    assert!(background("optional", &url).is_err());
    assert!(background("required", &blank).is_err());
    assert!(background("required", &text).is_ok());

    let open = reference(&app, "dev.example.input-policy", "open");
    assert!(start_workspace(&app, &open, &blank, session).is_ok());
    assert!(start_workspace(&app, &open, &text, session).is_ok());
    assert!(start_workspace(&app, &open, &url, session).is_err());
}

#[test]
fn workspace_none_and_required_policies_control_open_entry_and_admission() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut none_command = workspace_command();
    none_command["accepts"] = json!([]);
    none_command["inputPolicy"] = json!("none");
    let none_package = native_package(
        "dev.example.policy-none",
        "1.0.0",
        json!([context_read(&["core.text"])]),
        json!([]),
        json!([]),
        json!([none_command]),
    );
    approve(&mut store, &app, root.path(), "policy-none", &none_package);
    let mut required_command = workspace_command();
    required_command["inputPolicy"] = json!("required");
    let required_package = native_package(
        "dev.example.policy-required",
        "1.0.0",
        json!([context_read(&["core.text"])]),
        json!([]),
        json!([]),
        json!([required_command]),
    );
    approve(
        &mut store,
        &app,
        root.path(),
        "policy-required",
        &required_package,
    );

    let statuses = store.statuses();
    let none_status = statuses
        .iter()
        .find(|status| status.id == "dev.example.policy-none")
        .unwrap();
    assert_eq!(
        none_status.open_action_id.as_deref(),
        Some("native:dev.example.policy-none:open")
    );
    let required_status = statuses
        .iter()
        .find(|status| status.id == "dev.example.policy-required")
        .unwrap();
    assert_eq!(required_status.open_action_id, None);

    let registry = app.resolver.base_registry();
    let blank = blank_context(session);
    let text = text_context(session, "hello");
    assert!(registry
        .get("native:dev.example.policy-none:open")
        .unwrap()
        .matches(&blank));
    assert!(!registry
        .get("native:dev.example.policy-none:open")
        .unwrap()
        .matches(&text));
    assert!(registry
        .get("native:dev.example.policy-required:open")
        .unwrap()
        .matches(&text));
    assert!(!registry
        .get("native:dev.example.policy-required:open")
        .unwrap()
        .matches(&blank));

    let none = reference(&app, "dev.example.policy-none", "open");
    assert_eq!(none.input_policy, NativeInputPolicy::None);
    assert!(start_workspace(&app, &none, &text, session).is_err());
    assert!(start_workspace(&app, &none, &blank, session).is_ok());

    let required = reference(&app, "dev.example.policy-required", "open");
    assert_eq!(required.input_policy, NativeInputPolicy::Required);
    assert!(start_workspace(&app, &required, &blank, session).is_err());
    assert!(start_workspace(&app, &required, &text, session).is_ok());
}

#[test]
fn formula_change_reuses_the_formatted_source_hint_until_content_changes() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.format-hint",
        json!([context_read(&["core.text"])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "format-hint", &package);
    let input = open_text_workspace(&app, "dev.example.format-hint", "hello", session);

    app.native_workspace_set_formula(&input, "format-flag-1")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Automatic)
        .unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .output
            .as_deref(),
        Some("formatted")
    );

    app.native_workspace_set_formula(&input, "format-flag-2")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Automatic)
        .unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .output
            .as_deref(),
        Some("reused")
    );

    app.native_workspace_edit(&input, "changed", DiagnosticSelection::zero())
        .unwrap();
    app.native_workspace_set_formula(&input, "format-flag-3")
        .unwrap();
    app.native_workspace_compute(&input, ComputeTrigger::Automatic)
        .unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .output
            .as_deref(),
        Some("formatted")
    );
}

#[test]
fn repeated_workspace_open_and_dispose_releases_all_buffer_scopes() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.lifecycle",
        json!([context_read(&["core.text"])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "lifecycle", &package);

    assert_eq!(app.native_plugins.active_buffer_scopes(), 0);
    for _ in 0..32 {
        let input = open_text_workspace(&app, "dev.example.lifecycle", "hello", session);
        app.native_workspace_compute(&input, ComputeTrigger::Manual)
            .unwrap();
        assert_eq!(app.native_plugins.active_buffer_scopes(), 1);
        app.native_workspace_dispose(&input);
        assert_eq!(app.native_plugins.active_buffer_scopes(), 0);
    }
}

struct BlockingCurrent {
    calls: AtomicUsize,
    state: Mutex<(bool, bool)>,
    wake: Condvar,
}

impl BlockingCurrent {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            state: Mutex::new((false, false)),
            wake: Condvar::new(),
        })
    }

    fn current(self: &Arc<Self>) -> super::NativeCurrent {
        let gate = Arc::clone(self);
        Arc::new(move || {
            if gate.calls.fetch_add(1, Ordering::AcqRel) >= 1 {
                let (lock, wake) = (&gate.state, &gate.wake);
                let mut state = lock.lock().unwrap();
                state.0 = true;
                wake.notify_all();
                while !state.1 {
                    state = wake.wait(state).unwrap();
                }
            }
            true
        })
    }

    fn wait_entered(&self) {
        let (lock, wake) = (&self.state, &self.wake);
        let mut state = lock.lock().unwrap();
        while !state.0 {
            let (next, timeout) = wake
                .wait_timeout(state, std::time::Duration::from_secs(5))
                .unwrap();
            assert!(
                !timeout.timed_out(),
                "workspace request did not enter runtime"
            );
            state = next;
        }
    }

    fn release(&self) {
        let (lock, wake) = (&self.state, &self.wake);
        let mut state = lock.lock().unwrap();
        state.1 = true;
        wake.notify_all();
    }
}

#[test]
fn expired_action_cannot_write_storage_after_edit() {
    let root = tempfile::tempdir().unwrap();
    let platform = Arc::new(TestPlatform::default());
    let (app, session) = app_with(platform);
    let storage = ModuleStorageHost::memory().unwrap();
    app.configure_native_storage(storage.clone()).unwrap();
    let mut store = store(&app, root.path());
    let package = native_package(
        "dev.example.action-token",
        "1.0.0",
        json!([
            context_read(&["core.text"]),
            storage_permission(&["indent"])
        ]),
        json!(["indent"]),
        json!([]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "action-token", &package);
    let source = store.source_id("dev.example.action-token").unwrap();
    let namespace = storage_namespace("dev.example.action-token", &source);
    let binding = storage.bind_with_quota(&namespace, 64 * 1024, 16).unwrap();
    binding.put("indent", b"4").unwrap();
    let input = open_text_workspace(&app, "dev.example.action-token", "hello", session);

    let gate = BlockingCurrent::new();
    let worker_app = app.clone();
    let worker_input = input.clone();
    let current = gate.current();
    let action = std::thread::spawn(move || {
        worker_app
            .native_plugins
            .workspace_action(&worker_input, "storage-denied", current)
    });
    gate.wait_entered();
    app.native_workspace_edit(&input, "changed", DiagnosticSelection::zero())
        .unwrap();
    gate.release();
    assert!(action.join().unwrap().is_err());
    assert_eq!(binding.get("indent").unwrap(), Some(b"4".to_vec()));
}

#[test]
fn busy_action_does_not_cancel_running_action() {
    let (mut store, platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.busy-action",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "busy-action", &package);
    let input = open_text_workspace(&app, "dev.example.busy-action", "hello", session);
    let gate = BlockingCurrent::new();
    let worker_app = app.clone();
    let worker_input = input.clone();
    let current = gate.current();
    let action = std::thread::spawn(move || {
        worker_app
            .native_plugins
            .workspace_action(&worker_input, "copy-plugin", current)
    });
    gate.wait_entered();
    assert!(app
        .native_plugins
        .workspace_action(&input, "storage-denied", Arc::new(|| true),)
        .is_err());
    gate.release();
    let result = action.join().unwrap().unwrap();
    assert!(result.clipboard_written);
    assert_eq!(platform.writes.lock().unwrap().as_slice(), ["HELLO!"]);
}

#[test]
fn stale_paste_failure_does_not_cancel_newer_paste() {
    let (mut store, _platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.paste-token",
        json!([context_read(&["core.text"])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "paste-token", &package);
    let input = open_text_workspace(&app, "dev.example.paste-token", "hello", session);

    let first_gate = BlockingCurrent::new();
    let first_app = app.clone();
    let first_input = input.clone();
    let first_current = first_gate.current();
    let first = std::thread::spawn(move || {
        first_app.native_plugins.workspace_paste(
            &first_input,
            "first",
            DiagnosticSelection::zero(),
            true,
            first_current,
        )
    });
    first_gate.wait_entered();

    let second_gate = BlockingCurrent::new();
    let second_app = app.clone();
    let second_input = input.clone();
    let second_current = second_gate.current();
    let second = std::thread::spawn(move || {
        second_app.native_plugins.workspace_paste(
            &second_input,
            "second",
            DiagnosticSelection::zero(),
            true,
            second_current,
        )
    });
    second_gate.wait_entered();

    first_gate.release();
    assert!(first.join().unwrap().is_err());
    second_gate.release();
    assert!(matches!(
        second.join().unwrap().unwrap(),
        PasteOutcome::Applied { .. }
    ));
    assert_eq!(workspace_input(&app, &input), "SECOND-PASTED");
}

#[test]
fn standalone_workspace_preserves_launched_context_type() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!([TEXT, "core.url"]);
    let package = native_package(
        "dev.example.tool-context",
        "1.0.0",
        json!([context_read(&[TEXT, "core.url"])]),
        json!([]),
        json!([]),
        json!([command]),
    );
    approve(&mut store, &app, root.path(), "tool-context", &package);
    let input = open_test_workspace(
        &app,
        "dev.example.tool-context",
        &url_context(session, "https://example.com/path"),
        session,
    );
    let (child, snapshot) = app.native_workspace_tool_window(&input).unwrap();
    assert_eq!(
        child
            .native_plugins
            .workspace_context_filter(&snapshot.invocation_id)
            .unwrap()
            .launch_context_type
            .as_deref(),
        Some("core.url")
    );
    assert_eq!(snapshot.input, "HTTPS://EXAMPLE.COM/PATH");
}

#[test]
fn tool_window_preserves_structured_extension_context_and_draft() {
    let (mut store, _platform, app, session, root) = test_env();
    let context_type = "plugin.dev.example.structured.context";
    let mut command = workspace_command();
    command["accepts"] = json!([context_type]);
    let package = native_package_with_script(
        "dev.example.structured",
        "1.0.0",
        json!([context_read(&[context_type])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "structured", &package);

    let mut extension = ResolvedContext::new(
        context_type,
        ContextValue::Extension(
            json!({
                "text": "{\"a\":1}",
                "language": "json",
                "fileName": "data.json",
                "encoding": "UTF-8",
            })
            .to_string()
            .into(),
        ),
        ContextSource::SelectedText,
        "test",
    );
    extension.session_id = session;
    extension.revision = 0;

    let input = open_test_workspace(&app, "dev.example.structured", &extension, session);
    let launched = structured_context_value(&workspace_input(&app, &input));
    assert_eq!(launched["typeId"], context_type);
    assert_eq!(
        launched["value"],
        json!({"language": "json", "fileName": "data.json", "encoding": "UTF-8"})
    );
    assert_eq!(launched["text"], "{\"a\":1}");

    app.native_workspace_edit(&input, "edited draft", DiagnosticSelection::zero())
        .unwrap();
    let (child, child_snapshot) = app.native_workspace_tool_window(&input).unwrap();
    assert_ne!(child_snapshot.session_id, session);
    let received = structured_context_value(&child_snapshot.input);
    assert_eq!(received["typeId"], context_type);
    assert_eq!(
        received["value"],
        json!({"language": "json", "fileName": "data.json", "encoding": "UTF-8"})
    );
    assert_eq!(received["text"], "edited draft");
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );
    assert_eq!(
        child
            .native_plugins
            .workspace_buffer_stats(&child_snapshot.invocation_id)
            .unwrap(),
        (0, 0)
    );
    assert_eq!(workspace_input(&app, &input), "edited draft");
    child.native_workspace_dispose(&child_snapshot.invocation_id);
}

#[test]
fn tool_window_preserves_non_text_file_context_value() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!(["core.file"]);
    let package = native_package_with_script(
        "dev.example.file-context",
        "1.0.0",
        json!([context_read(&["core.file"])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "file-context", &package);

    let mut file = ResolvedContext::new(
        "core.file",
        ContextValue::File(std::path::PathBuf::from("/tmp/sample.json")),
        ContextSource::FinderSelection,
        "test",
    );
    file.session_id = session;
    file.revision = 0;

    let input = open_test_workspace(&app, "dev.example.file-context", &file, session);
    let launched = structured_context_value(&workspace_input(&app, &input));
    assert_eq!(launched["typeId"], "core.file");
    assert_eq!(launched["value"], "/tmp/sample.json");
    assert_eq!(launched["text"], Value::Null);

    app.native_workspace_edit(&input, "file draft", DiagnosticSelection::zero())
        .unwrap();
    let (child, child_snapshot) = app.native_workspace_tool_window(&input).unwrap();
    let received = structured_context_value(&child_snapshot.input);
    assert_eq!(received["typeId"], "core.file");
    assert_eq!(received["value"], "/tmp/sample.json");
    assert_eq!(received["text"], "file draft");
    assert_eq!(
        child
            .native_plugins
            .workspace_buffer_stats(&child_snapshot.invocation_id)
            .unwrap(),
        (0, 0)
    );
    child.native_workspace_dispose(&child_snapshot.invocation_id);
}

#[test]
fn tool_window_reflects_accepted_context_changes_and_ignores_rejected_ones() {
    let (mut store, _platform, app, session, root) = test_env();
    let context_type = "plugin.dev.example.context-update.context";
    let mut command = workspace_command();
    command["accepts"] = json!([context_type]);
    let package = native_package_with_script(
        "dev.example.context-update",
        "1.0.0",
        json!([context_read(&[context_type])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "context-update", &package);

    let extension = |text: &str, file_name: &str| {
        let mut context = ResolvedContext::new(
            context_type,
            ContextValue::Extension(
                json!({
                    "text": text,
                    "language": "json",
                    "fileName": file_name,
                    "encoding": "UTF-8",
                })
                .to_string()
                .into(),
            ),
            ContextSource::SelectedText,
            "test",
        );
        context.session_id = session;
        context.revision = 0;
        context
    };

    let input = open_test_workspace(
        &app,
        "dev.example.context-update",
        &extension("{\"a\":1}", "a.json"),
        session,
    );
    assert!(app
        .native_workspace_context_changed(&input, &extension("{\"b\":2}", "b.json"))
        .unwrap());
    let parent_after_update = app.native_workspace_snapshot(&input).unwrap();
    let updated = structured_context_value(&parent_after_update.input);
    assert_eq!(updated["typeId"], context_type);
    assert_eq!(updated["value"]["fileName"], "b.json");
    assert_eq!(updated["text"], "{\"b\":2}");

    let (child_after_update, child_update_snapshot) =
        app.native_workspace_tool_window(&input).unwrap();
    let received_update = structured_context_value(&child_update_snapshot.input);
    assert_eq!(received_update["typeId"], context_type);
    assert_eq!(
        received_update["value"],
        json!({"language": "json", "fileName": "b.json", "encoding": "UTF-8"})
    );
    assert_eq!(received_update["text"], parent_after_update.input);
    child_after_update.native_workspace_dispose(&child_update_snapshot.invocation_id);

    app.native_workspace_edit(&input, "local draft", DiagnosticSelection::zero())
        .unwrap();
    assert!(!app
        .native_workspace_context_changed(&input, &extension("{\"c\":3}", "c.json"))
        .unwrap());
    let (child_after_edit, child_edit_snapshot) = app.native_workspace_tool_window(&input).unwrap();
    let received_edit = structured_context_value(&child_edit_snapshot.input);
    assert_eq!(
        received_edit["value"],
        json!({"language": "json", "fileName": "b.json", "encoding": "UTF-8"})
    );
    assert_eq!(received_edit["text"], "local draft");
    child_after_edit.native_workspace_dispose(&child_edit_snapshot.invocation_id);
}

#[test]
fn tool_window_reparses_url_context_value_from_current_draft() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!(["core.url"]);
    let package = native_package_with_script(
        "dev.example.url-context",
        "1.0.0",
        json!([context_read(&["core.url"])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "url-context", &package);

    let input = open_test_workspace(
        &app,
        "dev.example.url-context",
        &url_context(session, "https://example.com/start"),
        session,
    );
    let launched = structured_context_value(&workspace_input(&app, &input));
    assert_eq!(launched["value"], "https://example.com/start");
    assert_eq!(launched["text"], "https://example.com/start");

    app.native_workspace_edit(
        &input,
        "https://example.com/edited",
        DiagnosticSelection::zero(),
    )
    .unwrap();
    let (child, snapshot) = app.native_workspace_tool_window(&input).unwrap();
    let received = structured_context_value(&snapshot.input);
    assert_eq!(received["typeId"], "core.url");
    assert_eq!(received["value"], "https://example.com/edited");
    assert_eq!(received["text"], "https://example.com/edited");
    child.native_workspace_dispose(&snapshot.invocation_id);
}

#[test]
fn tool_window_keeps_blank_entry_context_for_usage_and_filter() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!(["core.url"]);
    let package = native_package_with_script(
        "dev.example.blank-context",
        "1.0.0",
        json!([context_read(&["core.url"])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "blank-context", &package);

    let input = open_test_workspace(
        &app,
        "dev.example.blank-context",
        &blank_context(session),
        session,
    );
    let parent_input = workspace_input(&app, &input);
    assert_eq!(
        structured_context_value(&parent_input)["typeId"],
        Value::Null
    );

    let (child, snapshot) = app.native_workspace_tool_window(&input).unwrap();
    assert!(child
        .native_plugins
        .workspace_context_filter(&snapshot.invocation_id)
        .unwrap()
        .launch_context_type
        .is_none());
    let received = structured_context_value(&snapshot.input);
    assert_eq!(received["typeId"], crate::features::tools::ENTRY_CONTEXT);
    assert_eq!(received["text"], parent_input);
    assert_eq!(received["value"], Value::Null);

    let action = child
        .native_workspace_action(&snapshot.invocation_id, "copy-plugin")
        .unwrap();
    assert!(!action.clipboard_written);
    assert_eq!(
        usage_count_for_context(
            &child,
            "native:dev.example.blank-context:open",
            crate::features::tools::ENTRY_CONTEXT,
        ),
        1
    );
    assert_eq!(
        usage_count_for_context(&child, "native:dev.example.blank-context:open", "core.url"),
        0
    );
    child.native_workspace_dispose(&snapshot.invocation_id);
}

#[test]
fn composing_whole_document_paste_preserves_state_and_result_handle() {
    let (mut store, platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.composing-paste",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "composing-paste", &package);
    let input = open_text_workspace(&app, "dev.example.composing-paste", "hello", session);
    app.native_workspace_compute(&input, ComputeTrigger::Manual)
        .unwrap();
    let computed = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(computed.input, "HELLO");
    assert_eq!(computed.output.as_deref(), Some("HELLO"));
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    app.native_workspace_set_composing(&input, true).unwrap();
    let before = app.native_workspace_snapshot(&input).unwrap();
    assert!(before.composing);
    let error = app
        .native_workspace_paste(&input, "replacement", DiagnosticSelection::zero(), true)
        .unwrap_err();
    assert!(
        error.to_string().contains("composition is active"),
        "{error:#}"
    );
    assert_eq!(app.native_workspace_snapshot(&input).unwrap(), before);
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    app.native_workspace_set_composing(&input, false).unwrap();
    let copy = app.native_workspace_action(&input, "copy-result").unwrap();
    assert!(copy.clipboard_written);
    assert_eq!(platform.writes.lock().unwrap().as_slice(), ["HELLO"]);
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (5, 1)
    );

    app.native_workspace_set_composing(&input, true).unwrap();
    let outcome = app
        .native_workspace_paste(&input, "partial", DiagnosticSelection::zero(), false)
        .unwrap();
    assert_eq!(outcome, PasteOutcome::Original { consumed: false });
    let snapshot = app.native_workspace_snapshot(&input).unwrap();
    assert_eq!(snapshot.input, "partial");
    assert_eq!(snapshot.output, None);
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );
}

#[test]
fn indentation_change_invalidates_running_action_and_allows_a_new_one() {
    let (mut store, platform, app, session, root) = test_env();
    let package = workspace_package(
        "dev.example.indent-action",
        json!([context_read(&["core.text"]), clipboard()]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "indent-action", &package);
    let input = open_text_workspace(&app, "dev.example.indent-action", "hello", session);

    let old_gate = BlockingCurrent::new();
    let old_app = app.clone();
    let old_input = input.clone();
    let old_current = old_gate.current();
    let old = std::thread::spawn(move || {
        old_app
            .native_plugins
            .workspace_action(&old_input, "copy-plugin", old_current)
    });
    old_gate.wait_entered();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .busy_action_id
            .as_deref(),
        Some("copy-plugin")
    );

    app.native_workspace_set_indentation(&input, 4).unwrap();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .busy_action_id,
        None
    );

    let new_gate = BlockingCurrent::new();
    let new_app = app.clone();
    let new_input = input.clone();
    let new_current = new_gate.current();
    let new = std::thread::spawn(move || {
        new_app
            .native_plugins
            .workspace_action(&new_input, "copy-plugin", new_current)
    });
    new_gate.wait_entered();
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .busy_action_id
            .as_deref(),
        Some("copy-plugin")
    );

    old_gate.release();
    assert!(old.join().unwrap().is_err());
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .busy_action_id
            .as_deref(),
        Some("copy-plugin")
    );
    assert!(platform.writes.lock().unwrap().is_empty());

    new_gate.release();
    assert!(new.join().unwrap().unwrap().clipboard_written);
    assert_eq!(platform.writes.lock().unwrap().as_slice(), ["HELLO!"]);
    assert_eq!(
        app.native_workspace_snapshot(&input)
            .unwrap()
            .busy_action_id,
        None
    );
}

#[test]
fn accepted_context_reply_cannot_overwrite_a_later_paste() {
    let root = tempfile::tempdir().unwrap();
    let (app, session) = app_with(Arc::new(TestPlatform::default()));
    let mut store = store(&app, root.path());
    let id = "dev.example.context-paste";
    let package = workspace_package(
        id,
        json!([context_read(&[TEXT])]),
        json!([workspace_command()]),
    );
    approve(&mut store, &app, root.path(), "context-paste", &package);
    let input = open_text_workspace(&app, id, "initial", session);
    let gate = BlockingCurrent::new();
    let current = gate.current();
    let worker = app.clone();
    let ticket = input.clone();
    let context = std::thread::spawn(move || {
        worker.native_plugins.workspace_context_changed(
            &ticket,
            &text_context(session, "incoming"),
            current,
        )
    });
    gate.wait_entered();
    let paste = app.native_workspace_paste(&input, "later", DiagnosticSelection::zero(), true);
    gate.release();
    assert!(context.join().unwrap().unwrap());
    assert!(matches!(paste.unwrap(), PasteOutcome::Applied { .. }));
    assert_eq!(workspace_input(&app, &input), "LATER-PASTED");
    assert_eq!(
        app.native_plugins.workspace_buffer_stats(&input).unwrap(),
        (0, 0)
    );
}

#[test]
fn url_tool_window_only_forwards_authorized_text_or_an_allowed_blank_entry() {
    for (policy, accepts_text) in [("required", true), ("required", false), ("optional", false)] {
        let root = tempfile::tempdir().unwrap();
        let (app, session) = app_with(Arc::new(TestPlatform::default()));
        let mut store = store(&app, root.path());
        let id = "dev.example.url-draft";
        let mut command = workspace_command();
        let mut types = vec!["core.url"];
        if accepts_text {
            types.push(TEXT);
        }
        command["accepts"] = json!(types);
        command["inputPolicy"] = json!(policy);
        let package = native_package_with_script(
            id,
            "1.0.0",
            json!([context_read(&types)]),
            json!([]),
            json!([]),
            json!([command]),
            STRUCTURED_CONTEXT_SCRIPT,
        );
        approve(&mut store, &app, root.path(), "url-draft", &package);
        let input = open_test_workspace(
            &app,
            id,
            &url_context(session, "https://example.com/start"),
            session,
        );
        app.native_workspace_edit(&input, "plain draft", DiagnosticSelection::zero())
            .unwrap();
        let child = app.native_workspace_tool_window(&input);
        if accepts_text {
            let (child, snapshot) = child.unwrap();
            assert_eq!(
                structured_context_value(&snapshot.input),
                json!({
                    "typeId": TEXT, "text": "plain draft", "value": null
                })
            );
            child.native_workspace_dispose(&snapshot.invocation_id);
        } else {
            assert!(child.is_err());
        }
        app.native_workspace_clear(&input).unwrap();
        let child = app.native_workspace_tool_window(&input);
        if policy == "optional" {
            let (child, snapshot) = child.unwrap();
            assert_eq!(
                structured_context_value(&snapshot.input),
                json!({
                    "typeId": null, "text": null, "value": null
                })
            );
            child.native_workspace_dispose(&snapshot.invocation_id);
        } else {
            assert!(child.is_err());
        }
    }
}

#[test]
fn take_dispose_revokes_workspace_before_running_script() {
    let (mut store, _platform, app, session, root) = test_env();
    let mut command = workspace_command();
    command["accepts"] = json!(["core.url"]);
    let package = native_package_with_script(
        "dev.example.take-dispose",
        "1.0.0",
        json!([context_read(&["core.url"])]),
        json!([]),
        json!([]),
        json!([command]),
        STRUCTURED_CONTEXT_SCRIPT,
    );
    approve(&mut store, &app, root.path(), "take-dispose", &package);

    let input = open_test_workspace(
        &app,
        "dev.example.take-dispose",
        &url_context(session, "https://example.com/dispose"),
        session,
    );
    assert!(app.native_workspace_snapshot(&input).is_ok());

    let dispose = app
        .native_workspace_take_dispose(&input)
        .expect("workspace dispose runner");
    // Revocation happens synchronously before the background Dispose script runs.
    assert!(app.native_workspace_snapshot(&input).is_err());
    assert!(app.native_workspace_take_dispose(&input).is_none());
    dispose();
}
