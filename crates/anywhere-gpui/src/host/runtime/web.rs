use super::*;
use anywhere_core::application::web_plugins::WebDispatchOutcome;

impl LiveLauncher {
    pub fn web_packages(&self) -> HostRequest<Vec<WebPackage>> {
        let application = self.application.clone();
        self.blocking_request(move || web_packages_from(&application))
    }

    pub fn inspect_web_package(
        &self,
        path: std::path::PathBuf,
        cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> HostRequest<Option<WebPackageReview>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(None);
            }
            let review = application.inspect_web_package(&path)?;
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                let _ = application.cancel_web_review(&review.token);
                return Ok(None);
            }
            Ok(Some(review))
        })
    }

    pub fn cancel_web_review(&self, token: String) {
        let _ = self.application.cancel_web_review(&token);
    }

    pub fn approve_web_package(&self, token: String) -> HostRequest<Vec<WebPackage>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.approve_web_package(&token)?;
            web_packages_from(&application)
        })
    }

    pub fn change_web_package(
        &self,
        package: &WebPackage,
        operation: crate::host::WebPackageOperation,
    ) -> HostRequest<Vec<WebPackage>> {
        let application = self.application.clone();
        let id = package.id.clone();
        let source_id = package.source_id.clone();
        let digest = package.digest.clone();
        self.blocking_request(move || {
            application.change_web_package(&id, &source_id, &digest, operation)?;
            web_packages_from(&application)
        })
    }

    pub fn open_web_document(
        &self,
        invocation_id: String,
        resume_handle: Option<String>,
    ) -> HostRequest<WebDocument> {
        let application = self.application.clone();
        self.request(async move {
            application
                .open_web_document_view(&invocation_id, resume_handle.as_deref())
                .await
                .map(web_document)
        })
    }

    pub fn resume_web_document(&self, handle: String) -> HostRequest<WebDocument> {
        let application = self.application.clone();
        self.request(async move {
            application
                .open_web_document_view("", Some(handle.as_str()))
                .await
                .map(web_document)
        })
    }

    pub fn close_web_document(&self, handle: String) {
        let application = self.application.clone();
        self.runtime().spawn_blocking(move || {
            if let Err(error) = application.close_web_document(&handle) {
                tracing::warn!(%error, handle, "web_document_close_failed");
            }
        });
    }

    pub fn dispatch_web_frame(
        &self,
        handle: String,
        origin: String,
        main_frame: bool,
        frame: String,
    ) -> HostRequest<WebDispatchOutcome> {
        let application = self.application.clone();
        self.request(async move {
            application
                .dispatch_web_frame(&handle, &origin, main_frame, &frame)
                .await
        })
    }

    pub fn wait_web_state(&self, handle: String, after: u64) -> HostRequest<Option<String>> {
        let application = self.application.clone();
        self.request(async move { application.wait_web_state(&handle, after).await })
    }

    pub fn retain_preview(&self, id: String) {
        let application = self.application.application().clone();
        self.runtime().spawn_blocking(move || {
            if let Err(error) = application.retain_preview(&id) {
                tracing::warn!(%error, id, "preview_retain_failed");
            }
        });
    }

    pub fn release_preview(&self, id: String) {
        let application = self.application.application().clone();
        self.runtime().spawn_blocking(move || {
            if let Err(error) = application.release_preview(&id) {
                tracing::warn!(%error, id, "preview_release_failed");
            }
        });
    }

    pub fn query_web_list(
        &self,
        invocation_id: String,
        query: String,
        revision: u64,
    ) -> HostRequest<anywhere_protocol::web_plugin::WebListSnapshot> {
        let application = self.application.clone();
        self.request(async move {
            application
                .query_web_list(&invocation_id, &query, revision)
                .await
        })
    }

    pub fn execute_web_list_action(
        &self,
        invocation_id: String,
        revision: u64,
        item_id: String,
        action_id: String,
    ) -> HostRequest<anywhere_protocol::web_plugin::WebListActionOutcome> {
        let application = self.application.clone();
        self.request(async move {
            application
                .execute_web_list_action(&invocation_id, revision, &item_id, &action_id)
                .await
        })
    }

    pub fn close_web_list(&self, invocation_id: String) {
        let application = self.application.clone();
        self.runtime().spawn_blocking(move || {
            if let Err(error) = application.close_web_list(&invocation_id) {
                tracing::warn!(%error, invocation_id, "web_list_close_failed");
            }
        });
    }
}
