use super::{ApplicationRuntime, RuntimeError, RuntimeErrorKind, RuntimeResult};
use crate::application::web_plugins::{
    WebDispatchOutcome, WebDocumentBinding, WebHostAction, WebMessageSource,
};
use anyhow::{Context, Result};

/// Metadata needed by a native web surface after a document has been bound.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebDocumentView {
    pub binding: WebDocumentBinding,
    pub origin: String,
    pub entry: String,
    pub title: String,
    pub builtin: bool,
}

impl ApplicationRuntime {
    pub fn document(&self, handle: &str) -> RuntimeResult<WebDocumentBinding> {
        self.document
            .lock()
            .map_err(|_| {
                RuntimeError::new(
                    RuntimeErrorKind::Unavailable,
                    "web.document_unavailable",
                    "Web document state unavailable",
                )
            })?
            .as_ref()
            .filter(|binding| binding.runtime_id() == handle)
            .cloned()
            .ok_or_else(|| {
                RuntimeError::new(
                    RuntimeErrorKind::Stale,
                    "web.document_expired",
                    "Web document expired",
                )
            })
    }

    pub async fn open_web_document(
        &self,
        invocation_id: &str,
        resume_handle: Option<&str>,
    ) -> Result<WebDocumentBinding> {
        anyhow::ensure!(
            self.supports_web_ui(),
            "Legacy Web plugins are disabled in this WebView-free build"
        );
        let platform = self
            .shared
            .web_platform
            .context("Web tools are not enabled on this platform")?;
        let _opening = self.opening.lock().await;
        let binding = match resume_handle {
            Some(handle) => self.application.resume_web_document(
                &self.document(handle).map_err(anyhow::Error::new)?,
                platform,
            )?,
            None => self
                .application
                .bind_web_document(invocation_id, platform)?,
        };
        *self
            .document
            .lock()
            .map_err(|_| anyhow::anyhow!("Web document state unavailable"))? =
            Some(binding.clone());
        Ok(binding)
    }

    pub async fn open_web_document_view(
        &self,
        invocation_id: &str,
        resume_handle: Option<&str>,
    ) -> Result<WebDocumentView> {
        let binding = self.open_web_document(invocation_id, resume_handle).await?;
        let invocation = self
            .application
            .web_invocation(&binding, None)
            .context("Web invocation unavailable")?;
        let package = self
            .web_package_statuses()?
            .into_iter()
            .find(|package| {
                package.id == invocation.plugin_id
                    && package.enabled
                    && package.digest == binding.content_digest()
            })
            .context("Web package unavailable")?;
        Ok(WebDocumentView {
            origin: binding.origin().into(),
            entry: package.entry,
            title: package.name,
            builtin: package.builtin,
            binding,
        })
    }

    pub fn close_web_document(&self, handle: &str) -> Result<()> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application.close_web_document(&binding)?;
        let mut current = self
            .document
            .lock()
            .map_err(|_| anyhow::anyhow!("Web document state unavailable"))?;
        if current
            .as_ref()
            .is_some_and(|binding| binding.runtime_id() == handle)
        {
            *current = None;
        }
        Ok(())
    }

    pub async fn dispatch_web_frame(
        &self,
        handle: &str,
        origin: &str,
        main_frame: bool,
        frame: &str,
    ) -> Result<WebDispatchOutcome> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        Ok(self
            .application
            .dispatch_web_outcome(
                &binding,
                WebMessageSource {
                    runtime_id: binding.runtime_id(),
                    document_epoch: binding.document_epoch(),
                    origin,
                    main_frame,
                },
                frame,
            )
            .await)
    }

    /// Recheck the binding immediately before the frontend applies a window intent.
    pub fn validate_web_host_action(&self, action: &WebHostAction) -> Result<()> {
        let binding = self.document(&action.handle)?;
        anyhow::ensure!(
            binding.document_epoch() == action.document_epoch,
            "Web document changed"
        );
        self.application.validate_web_document(&binding, None)
    }

    pub fn web_resource(&self, handle: &str, path: &str) -> Result<Vec<u8>> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application.validate_web_document(&binding, None)?;
        let bytes = self
            .web_packages()?
            .as_ref()
            .context("Web tools are unavailable")?
            .resource(binding.content_digest(), path)?;
        self.application.validate_web_document(&binding, None)?;
        Ok(bytes)
    }

    pub async fn wait_web_state(&self, handle: &str, after: u64) -> Result<Option<String>> {
        let binding = self.document(handle).map_err(anyhow::Error::new)?;
        self.application
            .wait_web_state(&binding, after)
            .await
            .map_err(|_| anyhow::anyhow!("Plugin state unavailable"))
    }

    pub async fn query_web_list(
        &self,
        invocation_id: &str,
        query: &str,
        revision: u64,
    ) -> Result<anywhere_protocol::web_plugin::WebListSnapshot> {
        self.application
            .query_web_list(invocation_id, query, revision)
            .await
    }

    pub async fn execute_web_list_action(
        &self,
        invocation_id: &str,
        revision: u64,
        item_id: &str,
        action_id: &str,
    ) -> Result<anywhere_protocol::web_plugin::WebListActionOutcome> {
        self.application
            .execute_web_list_action(invocation_id, revision, item_id, action_id)
            .await
    }

    pub fn close_web_list(&self, invocation_id: &str) -> Result<()> {
        self.application.close_web_list(invocation_id)
    }
}
