//! Filesystem contexts: a path the user typed, and the directory the ambient application
//! was showing.
//!
//! The path recognizer is a provider like any other, not a separate resolver pipeline: it
//! accepts `core.text` and produces `core.file` or `core.directory`. The directory capture is
//! memoized per session and single-flight, because the platform call behind it is expensive
//! and a second revision must reuse the running one rather than start another.
use crate::core::context::provider::{ContextProvider, ProviderDescriptor};
use crate::core::context::{ContextSource, ContextValue, ExecutionContext, ResolvedContext};
use anyhow::{bail, Context, Result};
use anywhere_platform::{ApplicationInfo, ContextReadError, ContextReader};
use anywhere_protocol::*;
use async_trait::async_trait;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::watch;

/// `core.text` to `core.file` / `core.directory`.
pub struct PathProvider {
    descriptor: ProviderDescriptor,
}
impl Default for PathProvider {
    fn default() -> Self {
        Self {
            descriptor: ProviderDescriptor {
                id: "core.path".into(),
                accepts: vec![TEXT.into()],
                produces: vec![FILE.into(), DIRECTORY.into()],
                // Between the URL and JSON recognizers, reproducing the documented
                // recognition order exactly: a string that is both a URL and a path stays a
                // URL, and one that is both a JSON document and a path stays a path.
                priority: 5,
            },
        }
    }
}
#[async_trait]
impl ContextProvider for PathProvider {
    fn descriptor(&self) -> &ProviderDescriptor {
        &self.descriptor
    }
    async fn resolve(
        &self,
        input: &ResolvedContext,
        _: &ExecutionContext,
    ) -> Result<Vec<ResolvedContext>> {
        let ContextValue::Text(raw) = &input.value else {
            return Ok(vec![]);
        };
        if raw.trim().is_empty() {
            return Ok(vec![]);
        }
        // The check touches the file system, so it belongs on a blocking boundary.
        let raw = raw.clone();
        let resolved = tokio::task::spawn_blocking(move || recognize_path(&raw))
            .await
            .context("path recognition task failed")?;
        Ok(resolved.into_iter().collect())
    }
}

pub fn recognize_path(raw: &str) -> Option<ResolvedContext> {
    // Keep the original spelling first: trailing spaces may belong to a real
    // filename. Only retry the trimmed input if the exact path does not exist.
    let resolve = |input: &str| {
        anywhere_platform::paths::expand_home(input)?
            .canonicalize()
            .ok()
    };
    let path = resolve(raw).or_else(|| resolve(raw.trim()))?;
    let (type_id, value) = if path.is_dir() {
        (DIRECTORY, ContextValue::Directory(path))
    } else if path.is_file() {
        (FILE, ContextValue::File(path))
    } else {
        return None;
    };
    Some(ResolvedContext::new(
        type_id,
        value,
        ContextSource::UserInput,
        "core.path",
    ))
}

/// Resolves the original application directory at most once per session.
///
/// Capture starts on first use and is memoized in the session, so a later revision
/// reuses the running task instead of starting a second Finder Automation request.
/// The original application identity is frozen before the host takes focus and is
/// never re-read afterwards.
pub struct CurrentDirectoryProvider {
    descriptor: ProviderDescriptor,
    memo: Arc<DirectoryMemo>,
}
impl CurrentDirectoryProvider {
    pub fn new(memo: Arc<DirectoryMemo>) -> Self {
        Self {
            descriptor: ProviderDescriptor {
                id: "platform.current_directory".into(),
                accepts: vec![APPLICATION.into()],
                produces: vec![DIRECTORY.into()],
                priority: 0,
            },
            memo,
        }
    }
}
#[async_trait]
impl ContextProvider for CurrentDirectoryProvider {
    fn descriptor(&self) -> &ProviderDescriptor {
        &self.descriptor
    }
    async fn resolve(
        &self,
        input: &ResolvedContext,
        execution: &ExecutionContext,
    ) -> Result<Vec<ResolvedContext>> {
        let ContextValue::Application { bundle_id, .. } = &input.value else {
            return Ok(vec![]);
        };
        // The memo is bound to the application that actually owned the directory.
        if bundle_id != self.memo.bundle_id() {
            return Ok(vec![]);
        }
        match self.memo.directory(execution).await {
            Ok(Some(directory)) => Ok(vec![ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory(directory),
                ContextSource::ApplicationContext,
                &self.descriptor.id,
            )]),
            Ok(None) => Ok(vec![]),
            // An abandoned capture is not a failure the user should see: the revision that
            // asked for it no longer exists.
            Err(error) if !execution.is_current() => {
                tracing::debug!(error = %error, "directory_capture_abandoned");
                Ok(vec![])
            }
            // A frozen application may exit or restart while Automation is in
            // flight. Discard its directory, without retrying against a new app
            // or turning normal context expiry into a persistent search error.
            Err(error)
                if matches!(
                    error.downcast_ref::<ContextReadError>(),
                    Some(ContextReadError::ApplicationChanged | ContextReadError::Unsupported)
                ) =>
            {
                tracing::debug!(error = %error, "directory_capture_skipped");
                Ok(vec![])
            }
            Err(error) => bail!("{error:#}"),
        }
    }
}

/// Session-scoped, single-flight capture of one application's current directory.
pub struct DirectoryMemo {
    bundle_id: String,
    rx: watch::Receiver<Option<Result<Option<PathBuf>, Arc<anyhow::Error>>>>,
    /// Held so the channel stays open for later revisions.
    _tx: watch::Sender<Option<Result<Option<PathBuf>, Arc<anyhow::Error>>>>,
}

impl DirectoryMemo {
    /// Start the capture immediately. The task is independent of any request, so
    /// early typing cannot lose the directory and no second request can duplicate it.
    pub fn start(platform: Arc<dyn ContextReader>, frontmost: ApplicationInfo) -> Arc<Self> {
        let (tx, rx) = watch::channel(None);
        let publisher = tx.clone();
        let bundle_id = frontmost.bundle_id.clone();
        let bundle_id_for_log = bundle_id.clone();
        let pid = frontmost.pid;
        tokio::spawn(async move {
            let started = std::time::Instant::now();
            let result =
                tokio::task::spawn_blocking(move || platform.application_directory(&frontmost))
                    .await
                    .unwrap_or_else(|error| Err(anyhow::anyhow!("directory task failed: {error}")))
                    .map_err(Arc::new);
            tracing::info!(
                bundle_id = bundle_id_for_log,
                pid,
                failure_kind = ?result.as_ref().err().and_then(|error| error.downcast_ref::<ContextReadError>()),
                duration_us = started.elapsed().as_micros() as u64,
                found = result
                    .as_ref()
                    .map(|value| value.is_some())
                    .unwrap_or(false),
                "directory_capture_finished"
            );
            let _ = publisher.send(Some(result));
        });
        Arc::new(Self {
            bundle_id,
            rx,
            _tx: tx,
        })
    }

    pub fn bundle_id(&self) -> &str {
        &self.bundle_id
    }

    pub fn capture_status(&self) -> Option<anywhere_protocol::ContextCaptureStatus> {
        let borrowed = self.rx.borrow();
        let settled = borrowed.as_ref()?;
        Some(match settled {
            Ok(Some(_)) => anywhere_protocol::ContextCaptureStatus::Captured,
            Ok(None) => anywhere_protocol::ContextCaptureStatus::Empty,
            Err(error) => match error.downcast_ref::<ContextReadError>() {
                Some(ContextReadError::PermissionDenied) => {
                    anywhere_protocol::ContextCaptureStatus::PermissionDenied
                }
                Some(ContextReadError::Unsupported) => {
                    anywhere_protocol::ContextCaptureStatus::Unsupported
                }
                Some(ContextReadError::ApplicationChanged) => {
                    anywhere_protocol::ContextCaptureStatus::ApplicationChanged
                }
                Some(ContextReadError::Unavailable) => {
                    anywhere_protocol::ContextCaptureStatus::Unavailable
                }
                Some(ContextReadError::TimedOut) => {
                    anywhere_protocol::ContextCaptureStatus::TimedOut
                }
                Some(ContextReadError::TooLarge) => {
                    anywhere_protocol::ContextCaptureStatus::TooLarge
                }
                Some(ContextReadError::TooManyItems) => {
                    anywhere_protocol::ContextCaptureStatus::TooManyItems
                }
                None => anywhere_protocol::ContextCaptureStatus::Failed,
            },
        })
    }

    /// Wait for the capture. A second caller shares the same result.
    ///
    /// The wait is abandoned as soon as this call's session or revision is superseded.
    /// Letting it run to the 30s timeout would keep a blocking worker parked on a result
    /// no revision can use any more — the caller that is still current has its own wait.
    pub async fn directory(
        &self,
        execution: &ExecutionContext,
    ) -> Result<Option<PathBuf>, Arc<anyhow::Error>> {
        let mut rx = self.rx.clone();
        if rx.borrow().is_none() {
            tokio::select! {
                biased;
                changed = rx.changed() => {
                    if changed.is_err() {
                        return Err(Arc::new(anyhow::anyhow!("original application directory capture ended")));
                    }
                }
                _ = execution.superseded() => {
                    return Err(Arc::new(anyhow::anyhow!("directory capture abandoned: revision superseded")));
                }
                _ = tokio::time::sleep(DIRECTORY_TIMEOUT) => {
                    return Err(Arc::new(ContextReadError::TimedOut.into()));
                }
            }
        }
        let settled = rx.borrow().clone();
        match settled {
            Some(result) => result,
            None => Err(Arc::new(ContextReadError::TimedOut.into())),
        }
    }
}

const DIRECTORY_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_protocol::{DIRECTORY, FILE, TEXT};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn types(input: &str) -> Vec<String> {
        crate::features::recognized_contexts(input)
            .into_iter()
            .map(|context| context.type_id)
            .collect()
    }

    #[test]
    fn only_existing_regular_files_and_directories_are_paths() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("a file.txt");
        std::fs::write(&file, "test").unwrap();
        assert_eq!(types(file.to_str().unwrap()), [TEXT, FILE]);
        let spaced_file = directory.path().join("trailing space ");
        std::fs::write(&spaced_file, "test").unwrap();
        let resolved = recognize_path(spaced_file.to_str().unwrap()).unwrap();
        assert_eq!(
            resolved.value.text(),
            spaced_file.canonicalize().unwrap().to_str().unwrap()
        );
        assert_eq!(types(directory.path().to_str().unwrap()), [TEXT, DIRECTORY]);
        assert_eq!(
            types(directory.path().join("missing").to_str().unwrap()),
            [TEXT]
        );
    }

    #[test]
    fn home_paths_resolve_real_targets_and_preserve_spaces_and_tildes_in_names() {
        let home = anywhere_platform::paths::home_directory().expect("test user's home");
        let fixture = tempfile::tempdir_in(&home).unwrap();
        let directory = fixture.path().join("项目 with spaces");
        std::fs::create_dir(&directory).unwrap();
        let file = directory.join("config~～.txt ");
        std::fs::write(&file, "test").unwrap();
        for prefix in ["~", "～"] {
            let context = recognize_path(prefix).unwrap();
            assert_eq!(context.type_id, DIRECTORY);
            assert_eq!(context.value.path().unwrap(), home.canonicalize().unwrap());
            for (target, kind) in [(&directory, DIRECTORY), (&file, FILE)] {
                let input = format!(
                    "{prefix}/{}",
                    target.strip_prefix(&home).unwrap().to_str().unwrap()
                );
                let context = recognize_path(&input).unwrap();
                assert_eq!(context.type_id, kind);
                assert_eq!(context.source, ContextSource::UserInput);
                assert_eq!(
                    context.value.path().unwrap(),
                    target.canonicalize().unwrap()
                );
                assert_eq!(types(&input), [TEXT, kind]);
            }
            let padded = format!(
                "  {prefix}/{}  ",
                directory.strip_prefix(&home).unwrap().to_str().unwrap()
            );
            assert_eq!(
                recognize_path(&padded).unwrap().value.path().unwrap(),
                directory.canonicalize().unwrap()
            );
            let missing = format!(
                "{prefix}/{}/missing",
                fixture
                    .path()
                    .strip_prefix(&home)
                    .unwrap()
                    .to_str()
                    .unwrap()
            );
            assert_eq!(types(&missing), [TEXT]);
        }
    }

    #[tokio::test]
    async fn directory_memo_uses_only_context_capability_and_shares_capture() {
        struct DirectoryOnly {
            captures: AtomicUsize,
        }

        impl ContextReader for DirectoryOnly {
            fn application_directory(&self, _: &ApplicationInfo) -> Result<Option<PathBuf>> {
                self.captures.fetch_add(1, Ordering::SeqCst);
                Ok(Some(PathBuf::from("/context-only")))
            }
        }

        let platform = Arc::new(DirectoryOnly {
            captures: AtomicUsize::new(0),
        });
        let memo = DirectoryMemo::start(
            platform.clone(),
            ApplicationInfo {
                bundle_id: "test.context-only".into(),
                name: "Context Only".into(),
                pid: 7,
                instance_id: Some("instance".into()),
            },
        );
        let execution = ExecutionContext::detached(1, 0);
        let (first, second) = tokio::join!(memo.directory(&execution), memo.directory(&execution));

        assert_eq!(first.unwrap(), Some(PathBuf::from("/context-only")));
        assert_eq!(second.unwrap(), Some(PathBuf::from("/context-only")));
        assert_eq!(platform.captures.load(Ordering::SeqCst), 1);
    }
}
