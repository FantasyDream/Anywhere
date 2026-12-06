//! Preview only a current search candidate, without executing it or recording Usage.
use crate::application::{execution::request::ExecutionValidity, Application};
use crate::features::preview::{PreviewResource, PreviewStore};
use anyhow::{bail, Context, Result};
use anywhere_protocol::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

struct PendingPreview {
    resource: Option<PreviewResource>,
    store: Arc<Mutex<PreviewStore>>,
}

impl PendingPreview {
    fn publish(mut self) -> PreviewResource {
        self.resource.take().expect("pending preview resource")
    }
}

impl Drop for PendingPreview {
    fn drop(&mut self) {
        if let Some(resource) = self.resource.take() {
            crate::core::sync::lock_for_revoke(&self.store, "preview store").release(&resource.id);
        }
    }
}

impl Application {
    pub async fn preview_file(
        &self,
        session_id: SessionId,
        revision: Revision,
        candidate_id: CandidateId,
    ) -> Result<PreviewResource> {
        let validity = ExecutionValidity::capture(&self.resolver, session_id, revision);
        let policy = self.file_search_policy.clone();
        let file_scope = policy.snapshot()?;
        let generation = file_scope.generation;
        let context = {
            let session = self.session()?;
            if session.is_suspended()
                || !validity.is_current(&self.resolver)
                || session.input_mode != InputMode::FileSearch
                || session.execution.revision != Some(revision)
                || session.execution.action_catalog_version != Some(validity.catalog_version)
            {
                bail!("preview expired; choose a current file");
            }
            let candidate = session
                .execution_candidate(candidate_id.as_str())
                .context("preview target expired")?;
            if candidate.presentation.kind != CandidateKind::File
                || !session
                    .state
                    .candidates
                    .iter()
                    .any(|c| c.id == candidate_id)
            {
                bail!("preview requires a file search result");
            }
            candidate
                .context()
                .context("preview target missing")?
                .clone()
        };
        let previews = self.previews.clone();
        let permit = tokio::select! {
            permit = tokio::time::timeout(Duration::from_secs(2), self.preview_worker.clone().acquire_owned()) => permit.context("preview is busy")??,
            _ = validity.ticket.superseded() => bail!("preview expired"),
        };
        let resolver = self.resolver.clone();
        let is_current = move || validity.is_current(&resolver) && policy.is_current(generation);
        let worker_is_current = is_current.clone();
        let pending = tokio::time::timeout(
            Duration::from_secs(2),
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                if !worker_is_current() {
                    bail!("preview expired");
                }
                crate::features::filesystem::search::validate_target(&context)?;
                crate::features::filesystem::search::validate_in_scope(&context, &file_scope)?;
                let path = context
                    .value
                    .path()
                    .context("preview target missing")?
                    .to_path_buf();
                if !worker_is_current() {
                    bail!("preview expired");
                }
                let resource = previews
                    .lock()
                    .map_err(|_| anyhow::anyhow!("preview service unavailable"))?
                    .file(path)?;
                let pending = PendingPreview {
                    resource: Some(resource),
                    store: previews,
                };
                if !worker_is_current() {
                    bail!("preview expired");
                }
                Ok(pending)
            }),
        )
        .await
        .context("preview timed out")???;
        if !is_current() {
            bail!("preview expired");
        }
        Ok(pending.publish())
    }
}

impl Application {
    pub fn preview_clipboard(
        &self,
        history: &crate::features::clipboard::service::HistoryService,
        id: i64,
    ) -> Result<crate::features::preview::PreviewResource> {
        let mut prepared = None;
        let result = history.inspect_payload(id, |item, payload| {
            let resource = self
                .previews
                .lock()
                .map_err(|_| anyhow::anyhow!("preview service unavailable"))?
                .clipboard(&payload, item.summary)?;
            prepared = Some(resource.id.clone());
            Ok(resource)
        });
        match result {
            Ok(Some(resource)) => Ok(resource),
            result => {
                if let Some(id) = prepared {
                    self.release_preview(&id)?;
                }
                result?.context("clipboard entry expired")
            }
        }
    }
    pub fn retain_preview(&self, id: &str) -> Result<()> {
        self.previews
            .lock()
            .map_err(|_| anyhow::anyhow!("preview service unavailable"))?
            .retain(id)
    }
    pub fn release_preview(&self, id: &str) -> Result<()> {
        self.previews
            .lock()
            .map_err(|_| anyhow::anyhow!("preview service unavailable"))?
            .release(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abandoned_preview_releases_the_resource() {
        let store = Arc::new(Mutex::new(PreviewStore::default()));
        let file = tempfile::NamedTempFile::new().unwrap();
        let resource = store
            .lock()
            .unwrap()
            .file(file.path().to_path_buf())
            .unwrap();
        let id = resource.id.clone();
        let pending = PendingPreview {
            resource: Some(resource),
            store: store.clone(),
        };
        drop(pending);
        assert!(store.lock().unwrap().retain(&id).is_err());
    }

    #[tokio::test]
    async fn preview_file_rejects_policy_change_while_queued_and_releases_lease() {
        use crate::core::ranking::usage::MemoryUsage;
        let root_a = tempfile::tempdir().unwrap();
        let root_b = tempfile::tempdir().unwrap();
        let file = root_a.path().canonicalize().unwrap().join("sample.txt");
        std::fs::write(&file, "sample").unwrap();

        let registry = crate::application::builtin_registry();
        let candidate = crate::features::filesystem::search::file_candidates(
            vec![anywhere_platform::FileSearchHit {
                path: file,
                is_directory: false,
            }],
            "sample",
            &registry,
        )
        .pop()
        .unwrap();
        let candidate_id = candidate.presentation.id.clone();

        let app = Arc::new(Application::new(
            Arc::new(crate::application::source_catalog_tests::QuietPlatform),
            registry,
            Box::<MemoryUsage>::default(),
            vec![],
        ));
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_a.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        let session_id = app.begin_activation().unwrap();
        app.resolver.mark_current(session_id, 1);
        {
            let mut session = app.session().unwrap();
            session.input_mode = InputMode::FileSearch;
            session.state_mut().candidates = Arc::new(vec![candidate.presentation.clone()]);
            session.execution.revision = Some(1);
            session.resolution.committed_revision = Some(1);
            session.execution.action_catalog_version = Some(app.resolver.catalog.version());
            session
                .execution
                .candidates
                .insert(candidate_id.clone().into(), candidate);
        }

        let held_worker = app.preview_worker.clone().acquire_owned().await.unwrap();
        let queued = {
            let app = app.clone();
            let candidate_id = candidate_id.clone();
            tokio::spawn(async move { app.preview_file(session_id, 1, candidate_id).await })
        };
        tokio::task::yield_now().await;
        app.configure_file_search(
            true,
            anywhere_platform::FileSearchOptions {
                roots: vec![root_b.path().canonicalize().unwrap()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();
        drop(held_worker);

        assert!(queued.await.unwrap().is_err());
    }
}
