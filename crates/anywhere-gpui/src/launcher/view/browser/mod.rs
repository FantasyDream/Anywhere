//! Browser workbench page state, interaction and presentation.
use super::*;

mod controller;
mod model;
mod render;

pub use model::{BrowserPageModel, BrowserRowAction};

impl SearchTool<BrowserPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        self.pending.cancel();
        let session = self.model.session_id;
        self.model.close();
        if let (Some(live), Some(session_id)) = (live, session) {
            live.cancel_browser_session(session_id);
        }
    }

    pub(super) fn browser(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::BrowserWorkbench,
            l10n::browser_search_tabs_placeholder(locale),
            window,
            cx,
            |this, query, cx| {
                this.browser.model.set_query(query);
                this.schedule_browser_query(cx);
            },
        )
    }
}
