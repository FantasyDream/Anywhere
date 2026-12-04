use super::*;
use anywhere_core::features::browser::model::{BrowserQueryRequest, BrowserWorkbenchSnapshot};
use anywhere_platform::{BrowserKind, BrowserTabTarget};

impl LiveLauncher {
    pub fn open_browser_session(&self) -> anyhow::Result<u64> {
        self.application.browser_workbench().open_session()
    }

    pub fn cancel_browser_session(&self, session_id: u64) {
        let application = self.application.clone();
        self.runtime().spawn_blocking(move || {
            application.browser_workbench().cancel_session(session_id);
        });
    }

    pub fn query_browser_workbench(
        &self,
        request: BrowserQueryRequest,
    ) -> HostRequest<BrowserWorkbenchSnapshot> {
        let application = self.application.clone();
        self.request(async move {
            let service = application.browser_workbench();
            tokio::task::spawn_blocking(move || service.query(request))
                .await
                .context("browser workbench query worker failed")?
        })
    }

    pub fn activate_browser_tab(
        &self,
        target: BrowserTabTarget,
    ) -> HostRequest<BrowserActionResult> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.browser_workbench().activate_tab(&target)?;
            Ok(BrowserActionResult::Opened)
        })
    }

    pub fn close_browser_tab(
        &self,
        item_id: String,
        target: BrowserTabTarget,
    ) -> HostRequest<BrowserActionResult> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.browser_workbench().close_tab(&target)?;
            Ok(BrowserActionResult::Closed(item_id))
        })
    }

    pub fn open_browser_entry(
        &self,
        browser: BrowserKind,
        profile_id: Option<String>,
        url: String,
        default_browser: bool,
    ) -> HostRequest<BrowserActionResult> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let service = application.browser_workbench();
            if default_browser {
                service.open_in_default_browser(&url)?;
            } else {
                service.open_entry(browser, profile_id.as_deref(), &url)?;
            }
            Ok(BrowserActionResult::Opened)
        })
    }

    pub fn copy_browser_url(&self, url: String) -> HostRequest<BrowserActionResult> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.browser_workbench().copy_url(&url)?;
            Ok(BrowserActionResult::Copied)
        })
    }
}
