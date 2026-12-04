//! Launcher use cases: activate, update the query, execute a candidate.
//!
//! Each use case is one file. They assemble core algorithms with first-party features
//! registered in [`crate::features`]. Recognition, matching, ranking and storage live
//! elsewhere; this layer owns session lifecycle and snapshot publication.
pub mod activate;
pub mod application_history;
pub mod execute;
pub mod frontend_runtime;
pub mod launcher_service;
mod native_features;
pub mod settings_service;
pub mod update_query;

pub use launcher_service::{Application, SnapshotWait};

pub(crate) mod composition;
mod context_capture;
mod execution_request;
mod feature_catalog;
mod file_preview;
mod search_sources;
pub use crate::features::context_semantic;
pub use composition::builtin_registry;

mod session_coordinator;
mod session_model;
mod session_runtime;
mod snapshot;

mod app_actions;
mod application_index;
mod shortcuts;
pub use shortcuts::{BindingResolution, ShortcutAction, ShortcutApplication, ShortcutRoute};

mod history_object_actions;
mod object_actions;
pub use object_actions::ObjectActionSelection;

pub mod input_policy;
pub use input_policy::ActivationInput;

mod file_workspace;
mod source_runtime;
mod tool_window;

pub mod context_projection;
pub mod web_plugins;

#[cfg(test)]
mod source_catalog_tests;

#[cfg(test)]
mod feature_policy_tests;

#[cfg(test)]
mod execution_tests;
