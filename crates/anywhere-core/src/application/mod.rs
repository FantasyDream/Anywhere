//! Product use cases and composition.
pub mod application_history;
mod catalog;
mod execution;
mod files;
pub mod frontend_runtime;
pub(crate) mod js_sandbox;
pub mod launcher_service;
pub mod native_plugins;
mod session;
pub mod settings_service;
pub mod web_plugins;

pub use crate::features::context_semantic;
pub use catalog::composition::builtin_registry;
pub use catalog::shortcuts::{
    BindingResolution, ShortcutAction, ShortcutApplication, ShortcutRoute,
};
pub use execution::objects::ObjectActionSelection;
pub use launcher_service::{Application, SnapshotWait};
pub use session::input::ActivationInput;

#[cfg(test)]
mod execution_tests;
#[cfg(test)]
mod feature_policy_tests;
#[cfg(test)]
mod source_catalog_tests;
pub use execution::execute;
pub use session::activate;
pub use session::input as input_policy;
pub use session::projection as context_projection;
pub use session::query as update_query;
