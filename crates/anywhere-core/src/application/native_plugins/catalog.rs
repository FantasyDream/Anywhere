//! Pure native package catalog, action registration and read-only resolvers.
//!
//! Catalog preparation validates package metadata before publication. Resolver
//! execution is automatic and therefore denies every side-effecting capability.

use super::buffers::BufferStore;
use crate::{
    core::{
        action::{
            availability::AvailabilityRule,
            descriptor::{
                ActionDefinition, ActionExecutor, ActionRegistry, NativePluginCommandRef,
            },
            group::ActionGroup,
        },
        context::{
            provider::{ContextProvider, ProviderDescriptor},
            registry::ContextProviderRegistry,
            ContextValue, ExecutionContext, ResolvedContext,
        },
    },
    persistence::native_packages::NativeResourceFile,
};
use anyhow::{bail, ensure, Context, Result};
use anywhere_plugin::native::VerifiedNativePackage;
use anywhere_protocol::{
    native_bridge::{
        NativeContext, NativeEvent, NativeResponse, TextHandle, MAX_CONTROL_BYTES,
        MAX_RECOGNITION_BYTES, MAX_TEXT_BYTES,
    },
    native_plugin::{
        NativeCommand, NativePermission, NativePlatform, NativePluginManifest, NativeResolver,
    },
    ContextMatcher, TEXT,
};
use async_trait::async_trait;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const MAX_PACKAGES: usize = 64;
const MAX_COMMANDS: usize = 256;
const MAX_RESOLVERS: usize = 64;

/// Trusted Host approval for the exact package bytes and permission surface
/// accepted in the package review use case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativePackageApproval {
    pub plugin_id: String,
    pub content_digest: String,
    pub permissions: Vec<NativePermission>,
    pub source_id: String,
}

#[derive(Clone)]
pub(super) struct Registration {
    pub(super) platform: NativePlatform,
    pub(super) manifest: Arc<NativePluginManifest>,
    pub(super) digest: String,
    pub(super) source_id: String,
    pub(super) token: String,
    pub(super) entry_file: NativeResourceFile,
    pub(super) active: Arc<AtomicBool>,
}

impl Registration {
    pub(super) fn same_package_state(&self, other: &Self) -> bool {
        self.platform == other.platform
            && self.digest == other.digest
            && self.source_id == other.source_id
            && self.manifest == other.manifest
            && self.entry_file == other.entry_file
    }

    pub(super) fn storage_namespace(&self) -> String {
        super::storage_namespace(&self.manifest.id, &self.source_id)
    }

    pub(super) fn command(&self, command_id: &str) -> Option<&NativeCommand> {
        self.manifest
            .commands
            .iter()
            .find(|command| command.id == command_id)
    }

    pub(super) fn allows_context_type(&self, type_id: &str) -> bool {
        allows_context_type(&self.manifest, type_id)
    }

    pub(super) fn allows_storage_key(&self, key: &str) -> bool {
        self.manifest
            .storage_keys
            .iter()
            .any(|allowed| allowed == key)
            && self.manifest.permissions.iter().any(|permission| {
                matches!(
                    permission,
                    NativePermission::LocalStorage { keys } if keys.iter().any(|item| item == key)
                )
            })
    }

    pub(super) fn allows_clipboard_write(&self) -> bool {
        self.manifest
            .permissions
            .contains(&NativePermission::ClipboardWriteText {})
    }
}

#[derive(Clone, Default)]
pub struct NativePluginCatalog {
    pub(super) entries: BTreeMap<String, Registration>,
}

type ResolverSignature = Vec<(String, String, Vec<(String, Vec<String>, Vec<String>)>)>;

impl NativePluginCatalog {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub(super) fn resolver_signature(&self) -> ResolverSignature {
        self.entries
            .iter()
            .filter(|(_, entry)| !entry.manifest.resolvers.is_empty())
            .map(|(id, entry)| {
                (
                    id.clone(),
                    entry.digest.clone(),
                    entry
                        .manifest
                        .resolvers
                        .iter()
                        .map(|resolver| {
                            (
                                resolver.id.clone(),
                                resolver.accepts.clone(),
                                resolver.produces.clone(),
                            )
                        })
                        .collect(),
                )
            })
            .collect()
    }

    pub fn prepare(
        platform: NativePlatform,
        packages: impl IntoIterator<
            Item = (
                VerifiedNativePackage,
                NativePackageApproval,
                NativeResourceFile,
            ),
        >,
    ) -> Result<Self> {
        let mut entries = BTreeMap::new();
        let mut command_count = 0usize;
        let mut resolver_count = 0usize;
        for (package, approval, entry_file) in packages {
            ensure!(entries.len() < MAX_PACKAGES, "too many native plugins");
            let manifest = package.manifest();
            anywhere_plugin::native::validate_manifest(manifest)?;
            ensure!(
                manifest.platforms.contains(&platform),
                "unsupported native plugin platform"
            );
            ensure!(
                approval.plugin_id == manifest.id
                    && approval.content_digest == package.digest()
                    && approval.permissions == manifest.permissions,
                "native plugin approval does not match package"
            );
            ensure!(
                !approval.source_id.trim().is_empty()
                    && approval.source_id.len() <= 512
                    && !approval.source_id.chars().any(char::is_control),
                "invalid native plugin source identity"
            );
            ensure!(
                !entries.contains_key(&manifest.id),
                "duplicate native plugin id"
            );
            for resolver in &manifest.resolvers {
                for type_id in &resolver.accepts {
                    ensure!(
                        allows_context_type(manifest, type_id),
                        "native resolver context type is not granted"
                    );
                }
            }
            for command in &manifest.commands {
                for type_id in &command.accepts {
                    ensure!(
                        allows_context_type(manifest, type_id),
                        "native command context type is not granted"
                    );
                }
            }
            command_count = command_count
                .checked_add(manifest.commands.len())
                .context("native command count overflow")?;
            resolver_count = resolver_count
                .checked_add(manifest.resolvers.len())
                .context("native resolver count overflow")?;
            ensure!(command_count <= MAX_COMMANDS, "too many native commands");
            ensure!(resolver_count <= MAX_RESOLVERS, "too many native resolvers");

            let expected_entry = package.read_asset(
                &manifest.entry,
                anywhere_plugin::native::MAX_NATIVE_BUNDLE_BYTES,
            )?;
            ensure!(
                entry_file.read()? == expected_entry,
                "native entry does not match verified package"
            );

            entries.insert(
                manifest.id.clone(),
                Registration {
                    platform,
                    manifest: Arc::new(manifest.clone()),
                    digest: package.digest().into(),
                    source_id: approval.source_id,
                    token: super::token()?,
                    entry_file,
                    active: Arc::new(AtomicBool::new(true)),
                },
            );
        }
        Ok(Self { entries })
    }

    pub fn merge(&mut self, next: Self) -> Result<()> {
        ensure!(
            self.entries.len() + next.entries.len() <= MAX_PACKAGES,
            "too many native plugins"
        );
        ensure!(
            next.entries.keys().all(|id| !self.entries.contains_key(id)),
            "duplicate native plugin id"
        );
        let command_count: usize = self
            .entries
            .values()
            .chain(next.entries.values())
            .map(|entry| entry.manifest.commands.len())
            .sum();
        ensure!(command_count <= MAX_COMMANDS, "too many native commands");
        let resolver_count: usize = self
            .entries
            .values()
            .chain(next.entries.values())
            .map(|entry| entry.manifest.resolvers.len())
            .sum();
        ensure!(resolver_count <= MAX_RESOLVERS, "too many native resolvers");
        self.entries.extend(next.entries);
        Ok(())
    }

    pub(super) fn append_to(&self, base: &ActionRegistry) -> Result<ActionRegistry> {
        let mut next = base.clone();
        next.retain_contributors(|id| !id.starts_with("plugin:native:"));
        for entry in self.entries.values() {
            let contributor = format!("plugin:native:{}", entry.manifest.id);
            let group_id = format!("plugin.{}", entry.manifest.id);
            for (index, command) in entry.manifest.commands.iter().enumerate() {
                command
                    .validate_input_policy()
                    .map_err(anyhow::Error::msg)?;
                let allow_blank = command.input_policy.allows_blank_input();
                let reference = NativePluginCommandRef {
                    plugin_id: entry.manifest.id.clone(),
                    command_id: command.id.clone(),
                    registration: entry.token.clone(),
                    runtime: command.runtime,
                    input_policy: command.input_policy,
                };
                let mut accepts: BTreeSet<String> = command.accepts.iter().cloned().collect();
                if allow_blank {
                    accepts.insert(crate::features::tools::ENTRY_CONTEXT.to_owned());
                }
                let action = ActionDefinition {
                    localized_titles: command.localized_titles.clone(),
                    id: reference.action_id(),
                    title: command.title.clone(),
                    subtitle: Some(
                        command
                            .subtitle
                            .clone()
                            .unwrap_or_else(|| entry.manifest.name.clone()),
                    ),
                    shortcut: None,
                    accepts: accepts
                        .into_iter()
                        .map(|type_id| ContextMatcher { type_id })
                        .collect(),
                    executor: ActionExecutor::NativePlugin(reference),
                    availability: AvailabilityRule::Enabled,
                    base_priority: -(index as i32),
                    icon: command.icon.clone().unwrap_or_else(|| "code".into()),
                    group_id: group_id.clone(),
                    aliases: Vec::new(),
                    keywords: command.keywords.clone(),
                    owning_app: None,
                    menu_path: Vec::new(),
                    primary_action: false,
                    search_title: None,
                };
                next.register_owned(action, Some(&contributor))?;
            }
            next.remember_group(
                ActionGroup {
                    id: group_id,
                    title: entry.manifest.name.clone(),
                    icon: None,
                },
                false,
            );
        }
        Ok(next)
    }

    pub(super) fn append_providers(
        &self,
        base: &ContextProviderRegistry,
        session: Arc<crate::application::session::coordinator::SessionCoordinator>,
    ) -> Result<ContextProviderRegistry> {
        let mut next = base.clone();
        next.retain_contributors(|id| !id.starts_with("plugin:native:"));
        for entry in self.entries.values() {
            for resolver in &entry.manifest.resolvers {
                let provider = Arc::new(NativeResolverProvider {
                    descriptor: ProviderDescriptor {
                        id: format!("native.{}.{}", entry.manifest.id, resolver.id),
                        accepts: resolver.accepts.clone(),
                        produces: resolver.produces.clone(),
                        priority: -100,
                    },
                    plugin_id: entry.manifest.id.clone(),
                    resolver: resolver.clone(),
                    entry_file: entry.entry_file.clone(),
                    active: entry.active.clone(),
                    session: session.clone(),
                });
                let contributor = format!("plugin:native:{}", entry.manifest.id);
                next.register_owned(provider.clone(), Some(&contributor))?;
                if resolver.accepts.iter().any(|type_id| type_id == TEXT) {
                    let recognizer = provider.clone();
                    next.register_input_recognizer(
                        crate::core::context::input_recognizer::InputRecognizer {
                            id: format!("{}.recognize", provider.descriptor.id),
                            priority: -100,
                            recognize: Arc::new(move |text| {
                                if text.len() > MAX_RECOGNITION_BYTES {
                                    return None;
                                }
                                let (execution, input) =
                                    crate::application::js_sandbox::detached_text_execution(
                                        &recognizer.session,
                                        text,
                                    )?;
                                recognizer
                                    .resolve_blocking(&input, &execution, Duration::from_millis(75))
                                    .ok()?
                                    .into_iter()
                                    .next()
                            }),
                        },
                        Some(&contributor),
                    )?;
                }
            }
        }
        Ok(next)
    }
}

#[derive(Clone)]
struct NativeResolverProvider {
    descriptor: ProviderDescriptor,
    plugin_id: String,
    resolver: NativeResolver,
    entry_file: NativeResourceFile,
    active: Arc<AtomicBool>,
    session: Arc<crate::application::session::coordinator::SessionCoordinator>,
}

impl NativeResolverProvider {
    fn resolve_blocking(
        &self,
        input: &ResolvedContext,
        execution: &ExecutionContext,
        budget: Duration,
    ) -> Result<Vec<ResolvedContext>> {
        ensure!(
            self.active.load(Ordering::Acquire) && execution.is_current(),
            "native resolver expired"
        );
        if input.type_id == TEXT {
            if let ContextValue::Text(text) = &input.value {
                if text.len() > MAX_RECOGNITION_BYTES {
                    return Ok(Vec::new());
                }
            }
        }

        let scope = super::buffers::BufferScope::new(
            execution.session_id,
            format!("resolver.{}", self.plugin_id),
            1,
        );
        let buffers = Arc::new(Mutex::new(BufferStore::new()));
        let native_input = project_context_into(input, &buffers, &scope)?;

        let request_id = format!("resolve-{}", super::token()?);
        let event = NativeEvent::Resolve {
            request_id: request_id.clone(),
            resolver_id: self.resolver.id.clone(),
            input: native_input,
        };
        event
            .validate()
            .map_err(|message| anyhow::anyhow!(message))?;
        let event = serde_json::to_value(&event)?;
        let source = String::from_utf8(self.entry_file.read()?)?;
        let active = self.active.clone();
        let current_execution = execution.clone();
        let current: super::runtime::NativeCurrent =
            Arc::new(move || active.load(Ordering::Acquire) && current_execution.is_current());
        let host = Arc::new(ResolverHost {
            buffers: buffers.clone(),
            scope: scope.clone(),
        });
        let output =
            super::runtime::run_dispatch_with_budget(&source, &event, host, current, budget)
                .map_err(anyhow::Error::from)?;
        ensure!(
            self.active.load(Ordering::Acquire) && execution.is_current(),
            "native resolver expired"
        );
        let response: NativeResponse =
            serde_json::from_value(output).context("invalid native resolver response")?;
        response
            .validate_for_plugin(&self.plugin_id)
            .map_err(anyhow::Error::msg)?;
        let NativeResponse::Resolve {
            request_id: actual,
            result,
        } = response
        else {
            bail!("native resolver returned the wrong response kind");
        };
        ensure!(actual == request_id, "native resolver response mismatch");
        ensure!(
            result.len() <= 16,
            "native resolver returned too many contexts"
        );

        let buffers = buffers
            .lock()
            .map_err(|_| anyhow::anyhow!("buffer lock poisoned"))?;
        let mut resolved = Vec::with_capacity(result.len());
        for derived in result {
            ensure!(
                self.resolver
                    .produces
                    .iter()
                    .any(|type_id| type_id == &derived.type_id),
                "native resolver returned an undeclared context type"
            );
            let value = materialize_derived_value(derived.value, &buffers, &scope)?;
            let serialized = serde_json::to_string(&value)?;
            ensure!(
                serialized.len() <= MAX_CONTROL_BYTES,
                "native resolver context exceeds control budget"
            );
            resolved.push(ResolvedContext::new(
                &derived.type_id,
                ContextValue::Extension(Arc::from(serialized)),
                input.source,
                &self.descriptor.id,
            ));
        }
        Ok(resolved)
    }
}

#[async_trait]
impl ContextProvider for NativeResolverProvider {
    fn descriptor(&self) -> &ProviderDescriptor {
        &self.descriptor
    }

    async fn resolve(
        &self,
        input: &ResolvedContext,
        execution: &ExecutionContext,
    ) -> Result<Vec<ResolvedContext>> {
        let provider = self.clone();
        let input = input.clone();
        let execution = execution.clone();
        tokio::task::spawn_blocking(move || {
            provider.resolve_blocking(&input, &execution, Duration::from_millis(250))
        })
        .await?
    }
}

struct ResolverHost {
    buffers: Arc<Mutex<BufferStore>>,
    scope: super::buffers::BufferScope,
}

impl super::runtime::NativeRuntimeHost for ResolverHost {
    fn read(&self, handle: &TextHandle) -> Result<String, super::runtime::NativeHostError> {
        self.buffers
            .lock()
            .map_err(|_| super::runtime::NativeHostError::HostFailure)?
            .get(&self.scope, handle)
            .map(str::to_owned)
            .map_err(Into::into)
    }

    fn write(&self, text: &str) -> Result<TextHandle, super::runtime::NativeHostError> {
        self.buffers
            .lock()
            .map_err(|_| super::runtime::NativeHostError::HostFailure)?
            .put(&self.scope, text)
            .map_err(Into::into)
    }

    fn call(
        &self,
        _: &str,
        _: serde_json::Value,
    ) -> Result<serde_json::Value, super::runtime::NativeHostError> {
        Err(super::runtime::NativeHostError::PermissionDenied)
    }
}

fn allows_context_type(manifest: &NativePluginManifest, type_id: &str) -> bool {
    manifest.permissions.iter().any(|permission| {
        matches!(
            permission,
            NativePermission::ContextRead { types }
                if types
                    .iter()
                    .any(|allowed| allowed == type_id)
        )
    })
}

fn project_context_into(
    context: &ResolvedContext,
    buffers: &Arc<Mutex<BufferStore>>,
    scope: &super::buffers::BufferScope,
) -> Result<NativeContext> {
    let mut buffers = buffers
        .lock()
        .map_err(|_| anyhow::anyhow!("buffer lock poisoned"))?;
    project_context(context, &mut buffers, scope)
}

pub(super) fn project_context(
    context: &ResolvedContext,
    buffers: &mut BufferStore,
    scope: &super::buffers::BufferScope,
) -> Result<NativeContext> {
    let mut projected = NativeContext {
        type_id: Some(context.type_id.clone()),
        value: None,
        text: None,
    };
    match &context.value {
        ContextValue::Text(text) => {
            ensure!(
                text.len() <= MAX_TEXT_BYTES,
                "native Context text exceeds 1 MiB"
            );
            if !text.is_empty() {
                projected.text = Some(buffers.put(scope, text.as_ref())?);
            }
        }
        ContextValue::Url(url) => {
            let text = url.as_str();
            if !text.is_empty() {
                projected.text = Some(buffers.put(scope, text)?);
            }
            projected.value = Some(serde_json::Value::String(text.to_owned()));
        }
        ContextValue::File(path)
        | ContextValue::Directory(path)
        | ContextValue::Repository(path) => {
            projected.value = Some(serde_json::Value::String(
                path.to_string_lossy().into_owned(),
            ));
        }
        ContextValue::FileSelection(paths) => {
            projected.value = Some(serde_json::Value::Array(
                paths
                    .iter()
                    .map(|path| serde_json::Value::String(path.to_string_lossy().into_owned()))
                    .collect(),
            ));
        }
        ContextValue::Project {
            directory,
            label,
            properties,
        } => {
            projected.value = Some(serde_json::json!({
                "directory": directory.to_string_lossy(),
                "label": label.as_ref(),
                "properties": properties.as_ref(),
            }));
        }
        ContextValue::Application { bundle_id, name } => {
            projected.value = Some(serde_json::json!({
                "bundleId": bundle_id,
                "name": name,
            }));
        }
        ContextValue::Extension(raw) => {
            let mut value: serde_json::Value =
                serde_json::from_str(raw.as_ref()).context("invalid extension Context JSON")?;
            let mut rest = None;
            if let Some(object) = value.as_object_mut() {
                if let Some(serde_json::Value::String(text)) = object.get("text") {
                    if !text.is_empty() {
                        projected.text = Some(buffers.put(scope, text)?);
                    }
                    object.remove("text");
                }
                if !object.is_empty() {
                    rest = Some(serde_json::Value::Object(object.clone()));
                }
            }
            projected.value = rest.or_else(|| (!value.is_object()).then_some(value));
        }
    }
    Ok(projected)
}

/// Whether a committed Context projects to editable text for native workspaces.
/// Keep this in sync with the text-producing arms of `project_context`.
pub(super) fn context_value_has_text(value: &ContextValue) -> bool {
    match value {
        ContextValue::Text(text) => !text.is_empty(),
        ContextValue::Url(url) => !url.as_str().is_empty(),
        ContextValue::Extension(raw) => serde_json::from_str::<serde_json::Value>(raw.as_ref())
            .ok()
            .and_then(|value| {
                value
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .map(|text| !text.is_empty())
            })
            .unwrap_or(false),
        _ => false,
    }
}

fn materialize_derived_value(
    mut value: serde_json::Value,
    buffers: &BufferStore,
    scope: &super::buffers::BufferScope,
) -> Result<serde_json::Value> {
    if let Some(object) = value.as_object_mut() {
        let Some(candidate) = object.get("text").cloned() else {
            return Ok(value);
        };
        if let Ok(handle) = serde_json::from_value::<TextHandle>(candidate) {
            let body = buffers
                .get(scope, &handle)
                .context("native resolver returned an invalid text handle")?;
            object.insert("text".into(), serde_json::Value::String(body.to_owned()));
        }
    }
    Ok(value)
}
