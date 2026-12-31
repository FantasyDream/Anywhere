//! Native plugin execution primitives: bounded text buffers, a pure workspace
//! state machine and one-event QuickJS dispatch.

mod application;
pub mod buffers;
pub mod catalog;
pub mod packages;
pub mod runtime;
pub mod service;
#[cfg(test)]
mod tests;
pub mod workspace;

pub use buffers::{
    BufferError, BufferScope, BufferStore, MAX_HANDLES_PER_SCOPE, MAX_SCOPE_BYTES, MAX_TEXT_BYTES,
};
pub use catalog::{NativePackageApproval, NativePluginCatalog};
pub use packages::{
    NativePackageReview, NativePackageStatus, NativePackageStore, SameNativePackageVersion,
};
pub use runtime::{
    run_dispatch, run_dispatch_with_budget, run_native_event, NativeCurrent, NativeHostError,
    NativeRuntimeError, NativeRuntimeFailure, NativeRuntimeHost, NativeRuntimeHostFns,
    DEFAULT_CPU_BUDGET,
};
pub use service::{
    NativeActionExecution, NativePluginBroker, NativeWorkspaceSnapshot, NativeWorkspaceVersion,
    NATIVE_WORKSPACE_ROUTE,
};
pub use workspace::{
    ActionOutcome, ActionToken, ComputeOutcome, ComputeToken, ComputeTrigger, IndentationSource,
    NativeWorkspace, PasteOutcome, PasteToken, PendingClipboardWrite, WorkspaceContext,
    WorkspaceError, WorkspaceLifecycle, WorkspaceModeDefinition, WorkspaceOpen,
    DEFAULT_INDENTATION, MAX_ACTION_ID_BYTES, MAX_DIAGNOSTICS, MAX_DIAGNOSTIC_CODE_BYTES,
    MAX_DIAGNOSTIC_MESSAGE_BYTES,
};

use anyhow::Result;
use sha2::{Digest, Sha256};

/// Built-in native package archives embedded by the host when available.
pub const BUILTIN_NATIVE_PACKAGES: &[&[u8]] = &[include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/resources/builtin-native-plugins/dev.anywhere.json-workspace.awplugin"
))];

pub fn storage_namespace(plugin: &str, source: &str) -> String {
    format!(
        "native.{}",
        hex::encode(Sha256::digest(format!("{plugin}\0{source}").as_bytes()))
    )
}

pub(super) fn token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("native plugin identity unavailable: {error}"))?;
    Ok(hex::encode(bytes))
}
