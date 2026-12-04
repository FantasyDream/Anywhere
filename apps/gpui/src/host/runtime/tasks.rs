use super::*;

impl LiveLauncher {
    pub fn follow_executions(
        &self,
    ) -> tokio::sync::watch::Receiver<Option<Result<Vec<ExecutionRow>, String>>> {
        let application = self.application.application().clone();
        let (sender, receiver) = tokio::sync::watch::channel(None);
        self.runtime().spawn(async move {
            let mut updates = application.execution_updates();
            loop {
                let rows = application
                    .execution_sessions()
                    .map(|rows| rows.into_iter().map(execution_row).collect())
                    .map_err(|error| format!("{error:#}"));
                let failed = rows.is_err();
                sender.send_replace(Some(rows));
                if failed {
                    break;
                }
                tokio::select! {
                    _ = sender.closed() => break,
                    changed = updates.changed() => {
                        if changed.is_err() { break; }
                    }
                }
                tokio::select! {
                    _ = sender.closed() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(40)) => {}
                }
                let _ = updates.borrow_and_update();
            }
        });
        receiver
    }

    pub fn execution_detail(&self, id: String) -> HostRequest<ExecutionDetail> {
        let application = self.application.application().clone();
        self.blocking_request(move || {
            application
                .execution_session(&id)?
                .map(execution_detail)
                .ok_or_else(|| anyhow::anyhow!("execution session not found"))
        })
    }

    pub fn open_execution_directory(&self, id: String) -> HostRequest<()> {
        let application = self.application.application().clone();
        self.blocking_request(move || {
            let detail = application
                .execution_session(&id)?
                .map(execution_detail)
                .ok_or_else(|| anyhow::anyhow!("execution session not found"))?;
            let directory = std::path::Path::new(&detail.row.directory);
            anyhow::ensure!(
                directory.is_absolute() && directory.is_dir(),
                "working directory unavailable"
            );
            application.platform().open_directory(directory)?;
            Ok(())
        })
    }

    pub fn stop_execution(&self, id: String) -> HostRequest<()> {
        let application = self.application.application().clone();
        self.blocking_request(move || {
            application.stop_execution_session(&id)?;
            Ok(())
        })
    }

    pub fn remove_execution(&self, id: String) -> HostRequest<()> {
        let application = self.application.application().clone();
        self.blocking_request(move || {
            application.remove_execution_session(&id)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::time::Duration;

    fn test_process_request(directory: PathBuf) -> anywhere_platform::process::ProcessRequest {
        #[cfg(unix)]
        let (program, arguments) = (
            PathBuf::from("/bin/sh"),
            vec!["-c".to_owned(), "echo ok; sleep 0.25".to_owned()],
        );
        #[cfg(windows)]
        let (program, arguments) = {
            let program = std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
            (
                program,
                vec![
                    "/C".to_owned(),
                    "echo ok & ping -n 2 127.0.0.1 > nul".to_owned(),
                ],
            )
        };
        anywhere_platform::process::ProcessRequest {
            title: "Test task".to_owned(),
            program,
            arguments,
            directory,
            environment: BTreeMap::new(),
        }
    }

    #[test]
    fn follow_executions_publishes_initial_start_and_stop_updates() {
        let directory = tempfile::tempdir().unwrap();
        let plugins = directory.path().join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let live = LiveLauncher::open_at(RuntimePaths::new(directory.path().join("data"), plugins))
            .unwrap();
        let mut updates = live.follow_executions();

        let initial = live.runtime().block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    updates.changed().await.unwrap();
                    if let Some(value) = updates.borrow().clone() {
                        return value;
                    }
                }
            })
            .await
            .unwrap()
        });
        assert!(initial.unwrap().is_empty());

        let id = live
            .application
            .application()
            .start_execution_session_for_test(test_process_request(directory.path().to_path_buf()))
            .unwrap();
        let started = live.runtime().block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    updates.changed().await.unwrap();
                    if let Some(Ok(rows)) = updates.borrow().clone() {
                        if !rows.is_empty() {
                            return rows;
                        }
                    }
                }
            })
            .await
            .unwrap()
        });
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].id, id);

        live.application
            .application()
            .stop_execution_session(&id)
            .unwrap();
        let stopped = live.runtime().block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    updates.changed().await.unwrap();
                    if let Some(Ok(rows)) = updates.borrow().clone() {
                        if rows
                            .iter()
                            .any(|row| row.id == id && !row.status.is_active())
                        {
                            return rows;
                        }
                    }
                }
            })
            .await
            .unwrap()
        });
        assert_eq!(stopped.len(), 1);
        assert!(!stopped[0].status.is_active());

        drop(updates);
        let _ = live.application.application().shutdown_execution_sessions();
    }
}
