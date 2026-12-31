use super::*;

mod controller;
mod model;
mod render;

pub use model::AppHistoryPageModel;

impl SearchTool<AppHistoryPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        self.pending.cancel();
        self.model.session_generation = self.model.session_generation.wrapping_add(1);
        self.model.query_generation = self.model.query_generation.wrapping_add(1);
        self.model.close_object_actions();
        self.model.loading = false;
        if let (Some(live), Some(session_id)) = (live, self.model.session_id.take()) {
            live.cancel_app_history_session(session_id);
        }
    }

    pub(super) fn history(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::ApplicationHistory,
            l10n::app_history_search(locale),
            window,
            cx,
            |this, query, cx| {
                this.app_history.model.set_query(query);
                this.schedule_app_history_search(cx);
            },
        )
    }
}
