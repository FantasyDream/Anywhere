use super::*;

mod controller;
mod model;
mod render;

pub use model::WebListPageModel;

impl SearchTool<WebListPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        self.pending.cancel();
        let previous = self.model.invocation_id.take();
        self.model.close();
        if let (Some(live), Some(invocation_id)) = (live, previous) {
            live.close_web_list(invocation_id);
        }
    }

    pub(super) fn web_list(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::WebList,
            l10n::web_list_search_placeholder(locale),
            window,
            cx,
            |this, query, cx| {
                this.web_list.model.set_query(query);
                this.schedule_web_list_query(cx);
            },
        )
    }
}
