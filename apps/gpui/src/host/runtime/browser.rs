use super::*;
use anywhere_core::features::browser::model::BrowserQueryRequest;
use anywhere_platform::{BrowserKind, BrowserTabTarget};

impl LiveLauncher {
    pub fn open_browser_session(&self) -> anyhow::Result<u64> {
        self.application.browser_workbench()?.open_session()
    }

    pub fn cancel_browser_session(&self, session_id: u64) {
        let application = self.application.clone();
        self.runtime().spawn_blocking(move || {
            if let Ok(service) = application.browser_workbench() {
                service.cancel_session(session_id);
            }
        });
    }

    pub fn query_browser_workbench(&self, request: BrowserQueryRequest) -> Receiver<LiveEvent> {
        let application = self.application.clone();
        let revision = request.revision;
        self.spawn(async move {
            let service = match application.browser_workbench() {
                Ok(service) => service,
                Err(error) => {
                    return LiveEvent::BrowserError {
                        revision,
                        message: format!("{error:#}"),
                    };
                }
            };
            match tokio::task::spawn_blocking(move || service.query(request)).await {
                Ok(Ok(snapshot)) => LiveEvent::BrowserSnapshot(snapshot),
                Ok(Err(error)) => LiveEvent::BrowserError {
                    revision,
                    message: format!("{error:#}"),
                },
                Err(error) => LiveEvent::BrowserError {
                    revision,
                    message: format!("browser workbench query worker failed: {error}"),
                },
            }
        })
    }

    pub fn activate_browser_tab(&self, target: BrowserTabTarget) -> Receiver<LiveEvent> {
        let application = self.application.clone();
        self.spawn_blocking(move || {
            let service = application.browser_workbench()?;
            service.activate_tab(&target)?;
            Ok(LiveEvent::BrowserActionDone { copied_url: false })
        })
    }

    pub fn close_browser_tab(
        &self,
        item_id: String,
        target: BrowserTabTarget,
    ) -> Receiver<LiveEvent> {
        let application = self.application.clone();
        self.spawn_blocking(move || {
            let service = application.browser_workbench()?;
            service.close_tab(&target)?;
            Ok(LiveEvent::BrowserTabClosed { id: item_id })
        })
    }

    pub fn open_browser_entry(
        &self,
        browser: BrowserKind,
        profile_id: Option<String>,
        url: String,
        default_browser: bool,
    ) -> Receiver<LiveEvent> {
        let application = self.application.clone();
        self.spawn_blocking(move || {
            let service = application.browser_workbench()?;
            if default_browser {
                service.open_in_default_browser(&url)?;
            } else {
                service.open_entry(browser, profile_id.as_deref(), &url)?;
            }
            Ok(LiveEvent::BrowserActionDone { copied_url: false })
        })
    }

    pub fn copy_browser_url(&self, url: String) -> Receiver<LiveEvent> {
        let application = self.application.clone();
        self.spawn_blocking(move || {
            let service = application.browser_workbench()?;
            service.copy_url(&url)?;
            Ok(LiveEvent::BrowserActionDone { copied_url: true })
        })
    }
}
