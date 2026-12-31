use super::{
    runtime_host::RuntimeRequestToken, InvocationKind, NativeInvocation, NativePluginService,
    NativeUsage, PreparedReference, PreparedWorkspaceOpen, WorkspaceContextSnapshot,
    WorkspaceInvocation, WorkspaceStart, NATIVE_STORAGE_BYTES, NATIVE_STORAGE_KEYS,
};
use crate::{
    application::native_plugins::{
        buffers::BufferScope,
        catalog::{project_context, Registration},
        runtime::NativeHostError,
        storage_namespace,
        workspace::{
            NativeWorkspace, WorkspaceContext, WorkspaceModeDefinition, WorkspaceOpen,
            DEFAULT_INDENTATION,
        },
    },
    core::context::{ContextValue, ResolvedContext},
};
use anyhow::{ensure, Context, Result};
use anywhere_protocol::{
    native_bridge::{NativeSelection, NativeSelectionDirection},
    native_plugin::{NativeCommandRuntime, NativeInputPolicy, NativePluginManifest},
    SessionId,
};
use std::{
    collections::BTreeSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

impl NativePluginService {
    pub(super) fn next_auth_generation(&mut self) -> Result<u64> {
        self.auth_seq = self
            .auth_seq
            .checked_add(1)
            .context("native plugin authorization generation exhausted")?;
        Ok(self.auth_seq)
    }

    pub(super) fn discard_invocation(&mut self, invocation_id: &str) {
        let Some(invocation) = self.invocations.remove(invocation_id) else {
            return;
        };
        invocation.active.store(false, Ordering::Release);
        match invocation.kind {
            InvocationKind::Background { scope } => {
                self.buffers.drop_scope(&scope);
            }
            InvocationKind::Workspace(mut workspace) => {
                workspace.cancel_compute();
                workspace.workspace.expire(&mut self.buffers);
            }
        }
    }

    pub(super) fn open_workspace_invocation(
        &mut self,
        invocation_id: &str,
        start: WorkspaceStart<'_>,
        session_id: SessionId,
        revision: anywhere_protocol::Revision,
        source_app: &str,
    ) -> Result<PreparedWorkspaceOpen> {
        let WorkspaceStart {
            reference,
            context,
            projection,
        } = start;
        let scope = BufferScope::new(session_id, invocation_id.to_owned(), 1);
        let (manifest, digest, registration, source_id, entry_file, entry_active, usage) = self
            .prepare_reference(
                reference,
                NativeCommandRuntime::Workspace,
                context,
                session_id,
                revision,
                source_app,
            )?;
        let command = manifest
            .commands
            .iter()
            .find(|command| command.id == reference.command_id)
            .context("native workspace command missing")?;
        let page = command
            .page
            .clone()
            .context("native workspace page missing")?;
        let default_mode = page
            .modes
            .first()
            .context("native workspace has no mode")?
            .id
            .clone();
        let modes = page
            .modes
            .iter()
            .map(|mode| WorkspaceModeDefinition {
                id: mode.id.clone(),
                prefix: mode.prefix.clone(),
            })
            .collect::<Vec<_>>();
        let accepts_context = command.accepts.iter().cloned().collect::<BTreeSet<_>>();
        let launch_context_id = (!context.id.is_empty()).then(|| context.id.clone());
        let preferred = self.preferred_indentation(&manifest, &source_id, &default_mode)?;
        let auth_generation = self.next_auth_generation()?;
        let mut native_context = if context.type_id == crate::features::tools::ENTRY_CONTEXT {
            match &context.value {
                ContextValue::Text(text) if !text.is_empty() => {
                    Some(project_context(context, &mut self.buffers, &scope)?)
                }
                _ => None,
            }
        } else {
            Some(project_context(context, &mut self.buffers, &scope)?)
        };
        if let (Some(native_context), Some(projection)) = (native_context.as_mut(), projection) {
            native_context.value = projection.value;
        }
        let launch_context =
            (context.type_id != crate::features::tools::ENTRY_CONTEXT).then(|| {
                WorkspaceContextSnapshot {
                    type_id: context.type_id.clone(),
                    value: native_context
                        .as_ref()
                        .and_then(|context| context.value.clone()),
                }
            });
        let current_context = launch_context.clone();
        let startup_text = native_context
            .as_ref()
            .and_then(|context| context.text.as_ref())
            .map(|handle| {
                self.buffers
                    .get(&scope, handle)
                    .map(str::to_owned)
                    .map_err(anyhow::Error::from)
            })
            .transpose();
        let startup_text = match startup_text {
            Ok(startup_text) => startup_text,
            Err(error) => {
                self.buffers.drop_scope(&scope);
                return Err(error);
            }
        };
        let source_key = (!context.id.is_empty())
            .then(|| context.id.clone())
            .or_else(|| {
                (!context.provider_id.is_empty())
                    .then(|| format!("{}:{}", context.provider_id, context.type_id))
            });
        let startup = startup_text.map(|_| WorkspaceContext {
            source: source_key.unwrap_or_else(|| "startup".into()),
            context: native_context.clone().expect("startup text has context"),
            selection: None,
            indentation: Some(preferred),
        });
        let initial_indent = startup
            .as_ref()
            .and_then(|value| value.indentation)
            .unwrap_or(preferred);
        let open = WorkspaceOpen {
            session_id,
            plugin_id: reference.plugin_id.clone(),
            digest: digest.clone(),
            auth_generation,
            page_id: invocation_id.to_owned(),
            modes: modes.clone(),
            default_mode: default_mode.clone(),
            formulas: modes
                .iter()
                .map(|mode| (mode.id.clone(), String::new()))
                .collect(),
            indentation: initial_indent,
            selection: Some(caret_selection(0)),
            startup,
            pending_contexts: Vec::new(),
        };
        let workspace = match NativeWorkspace::open(open, &self.buffers) {
            Ok(workspace) => workspace,
            Err(error) => {
                self.buffers.drop_scope(&scope);
                return Err(error.into());
            }
        };
        let invocation_active = Arc::new(AtomicBool::new(true));
        self.invocations.insert(
            invocation_id.to_owned(),
            NativeInvocation {
                plugin_id: reference.plugin_id.clone(),
                command_id: reference.command_id.clone(),
                digest,
                registration,
                session_id,
                active: invocation_active.clone(),
                usage: usage.clone(),
                kind: InvocationKind::Workspace(Box::new(WorkspaceInvocation {
                    page,
                    workspace,
                    active_compute: None,
                    accepts_context: accepts_context.clone(),
                    launch_context,
                    current_context,
                    launch_context_id: launch_context_id.clone(),
                })),
            },
        );
        Ok(PreparedWorkspaceOpen {
            scope,
            entry_file,
            entry_active,
            native_context,
            initial_indent,
            default_mode,
            usage,
            invocation_active,
        })
    }

    pub(super) fn prepare_reference(
        &mut self,
        reference: &crate::core::action::descriptor::NativePluginCommandRef,
        expected_runtime: NativeCommandRuntime,
        context: &ResolvedContext,
        _session_id: SessionId,
        _revision: anywhere_protocol::Revision,
        source_app: &str,
    ) -> Result<PreparedReference> {
        ensure!(
            reference.runtime == expected_runtime,
            "native command runtime mismatch"
        );
        let entry = self
            .catalog
            .entries
            .get(&reference.plugin_id)
            .context("native plugin is not active")?;
        ensure!(
            entry.active.load(Ordering::Acquire) && entry.token == reference.registration,
            "native plugin registration expired"
        );
        let command = entry
            .command(&reference.command_id)
            .context("native command no longer exists")?;
        ensure!(
            command.runtime == expected_runtime,
            "native command runtime changed"
        );
        ensure!(
            reference.input_policy == command.input_policy,
            "native command input policy changed"
        );
        command
            .validate_input_policy()
            .map_err(anyhow::Error::msg)?;
        let context_type = context.type_id.as_str();
        let blank_input = context_type == crate::features::tools::ENTRY_CONTEXT;
        let accepts = command
            .accepts
            .iter()
            .any(|type_id| type_id == context_type);
        if !blank_input {
            ensure!(
                entry.allows_context_type(context_type),
                "native plugin lacks context.read permission"
            );
        }
        match command.input_policy {
            NativeInputPolicy::None => {
                ensure!(blank_input, "native command only accepts blank input");
            }
            NativeInputPolicy::Optional => {
                ensure!(
                    blank_input || accepts,
                    "native command does not accept this object"
                );
            }
            NativeInputPolicy::Required => {
                ensure!(!blank_input, "native command requires a recognized object");
                ensure!(accepts, "native command does not accept this object");
            }
        }
        let usage = NativeUsage {
            action_id: reference.action_id(),
            context_type: context.type_id.clone(),
            source_app: source_app.to_owned(),
        };
        Ok((
            entry.manifest.clone(),
            entry.digest.clone(),
            entry.token.clone(),
            entry.source_id.clone(),
            entry.entry_file.clone(),
            entry.active.clone(),
            usage,
        ))
    }

    pub(super) fn preferred_indentation(
        &self,
        manifest: &NativePluginManifest,
        source_id: &str,
        _mode: &str,
    ) -> Result<u8> {
        let allower = manifest.storage_keys.iter().any(|key| key == "indent")
            && manifest.permissions.iter().any(|permission| {
                matches!(
                    permission,
                    anywhere_protocol::native_plugin::NativePermission::LocalStorage { keys }
                        if keys.iter().any(|key| key == "indent")
                )
            });
        if !allower {
            return Ok(DEFAULT_INDENTATION);
        }
        let Some(storage) = &self.storage else {
            return Ok(DEFAULT_INDENTATION);
        };
        let namespace = storage_namespace(&manifest.id, source_id);
        let store =
            storage.bind_with_quota(&namespace, NATIVE_STORAGE_BYTES, NATIVE_STORAGE_KEYS)?;
        let Some(bytes) = store.get("indent")? else {
            return Ok(DEFAULT_INDENTATION);
        };
        match serde_json::from_slice::<u8>(&bytes) {
            Ok(value @ (2 | 4)) => Ok(value),
            _ => Ok(DEFAULT_INDENTATION),
        }
    }

    pub(super) fn entry_for_invocation(&self, invocation_id: &str) -> Result<&Registration> {
        let invocation = self
            .invocations
            .get(invocation_id)
            .context("native invocation expired")?;
        let entry = self
            .catalog
            .entries
            .get(&invocation.plugin_id)
            .context("native plugin is not active")?;
        ensure!(
            entry.active.load(Ordering::Acquire)
                && entry.token == invocation.registration
                && entry.digest == invocation.digest,
            "native plugin grant expired"
        );
        Ok(entry)
    }

    pub(super) fn ensure_invocation_current(&self, invocation_id: &str) -> Result<()> {
        let invocation = self
            .invocations
            .get(invocation_id)
            .context("native invocation expired")?;
        ensure!(
            invocation.active.load(Ordering::Acquire),
            "native invocation is suspended"
        );
        self.entry_for_invocation(invocation_id)?;
        Ok(())
    }

    pub(super) fn ensure_runtime_current(
        &self,
        invocation_id: &str,
        scope: &BufferScope,
        generation: Option<u64>,
    ) -> Result<(), NativeHostError> {
        let invocation = self
            .invocations
            .get(invocation_id)
            .ok_or(NativeHostError::Cancelled)?;
        if !invocation.active.load(Ordering::Acquire) {
            return Err(NativeHostError::Cancelled);
        }
        if !scope.page_id.is_empty() && scope.generation == 0 {
            return Err(NativeHostError::InvalidRequest);
        }
        if let Some(generation) = generation {
            let InvocationKind::Workspace(workspace) = &invocation.kind else {
                return Err(NativeHostError::InvalidRequest);
            };
            if workspace.workspace.generation() != generation
                || !workspace.workspace.is_active()
                || workspace.workspace.auth_generation() == 0
            {
                return Err(NativeHostError::Cancelled);
            }
        }
        let entry = self
            .catalog
            .entries
            .get(&invocation.plugin_id)
            .ok_or(NativeHostError::Cancelled)?;
        if !entry.active.load(Ordering::Acquire)
            || entry.token != invocation.registration
            || entry.digest != invocation.digest
        {
            return Err(NativeHostError::Cancelled);
        }
        Ok(())
    }

    pub(super) fn ensure_runtime_request_current(
        &self,
        invocation_id: &str,
        scope: &BufferScope,
        generation: Option<u64>,
        token: Option<&RuntimeRequestToken>,
    ) -> Result<(), NativeHostError> {
        self.ensure_runtime_current(invocation_id, scope, generation)?;
        let Some(token) = token else {
            return Ok(());
        };
        let invocation = self
            .invocations
            .get(invocation_id)
            .ok_or(NativeHostError::Cancelled)?;
        let InvocationKind::Workspace(workspace) = &invocation.kind else {
            return Err(NativeHostError::InvalidRequest);
        };
        if workspace.workspace.scope() != *scope {
            return Err(NativeHostError::Cancelled);
        }
        let current = match token {
            RuntimeRequestToken::Compute(token) => {
                workspace.workspace.compute_token_is_current(token)
            }
            RuntimeRequestToken::Paste(token) => workspace.workspace.paste_token_is_current(token),
            RuntimeRequestToken::Action(token) => {
                workspace.workspace.action_token_is_current(token)
            }
        };
        if current {
            Ok(())
        } else {
            Err(NativeHostError::Cancelled)
        }
    }
}

pub(super) fn caret_selection(offset: u32) -> NativeSelection {
    NativeSelection {
        start: offset,
        end: offset,
        direction: NativeSelectionDirection::None,
    }
}
