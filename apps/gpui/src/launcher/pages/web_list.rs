use anywhere_protocol::web_plugin::{PluginListAction, PluginListItem, WebListSnapshot};

#[derive(Clone, Debug, Default)]
pub struct WebListPageModel {
    pub invocation_id: Option<String>,
    pub title: String,
    pub placeholder: Option<String>,
    pub empty_title: Option<String>,
    pub empty_subtitle: Option<String>,
    pub query: String,
    pub revision: u64,
    pub loading: bool,
    pub error: Option<String>,
    pub items: Vec<PluginListItem>,
    pub selected: usize,
    pub actions_open: bool,
    pub action_selected: usize,
}

impl WebListPageModel {
    pub fn begin_open(&mut self, invocation_id: String) {
        self.invocation_id = Some(invocation_id);
        self.title.clear();
        self.placeholder = None;
        self.empty_title = None;
        self.empty_subtitle = None;
        self.query.clear();
        self.revision = self.revision.wrapping_add(1);
        self.loading = true;
        self.error = None;
        self.items.clear();
        self.selected = 0;
        self.actions_open = false;
        self.action_selected = 0;
    }

    pub fn close(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.invocation_id = None;
        self.loading = false;
        self.error = None;
        self.items.clear();
        self.selected = 0;
        self.actions_open = false;
        self.action_selected = 0;
    }

    pub fn next_query_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.actions_open = false;
        self.action_selected = 0;
        self.loading = true;
        self.error = None;
        self.revision
    }

    pub fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.actions_open = false;
            self.action_selected = 0;
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: WebListSnapshot) -> bool {
        if self.invocation_id.as_deref() != Some(snapshot.invocation_id.as_str())
            || snapshot.revision != self.revision
        {
            return false;
        }
        let previous = self.selected_item().map(|item| item.id.clone());
        self.title = snapshot.title;
        self.placeholder = snapshot.placeholder;
        self.empty_title = snapshot.empty_title;
        self.empty_subtitle = snapshot.empty_subtitle;
        self.items = snapshot.items;
        self.loading = false;
        self.error = None;
        self.selected = previous
            .and_then(|id| self.items.iter().position(|item| item.id == id))
            .unwrap_or(0);
        if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
        self.action_selected = 0;
        true
    }

    pub fn fail(&mut self, invocation_id: &str, revision: u64, message: String) -> bool {
        if self.invocation_id.as_deref() != Some(invocation_id) || revision != self.revision {
            return false;
        }
        self.loading = false;
        self.error = Some(message);
        self.actions_open = false;
        true
    }

    pub fn can_execute(&self, revision: u64) -> bool {
        self.revision == revision && !self.loading && self.error.is_none()
    }

    pub fn selected_item(&self) -> Option<&PluginListItem> {
        self.items.get(self.selected)
    }

    pub fn primary_action(&self) -> Option<&PluginListAction> {
        if !self.can_execute(self.revision) {
            return None;
        }
        self.selected_item()?.actions.first()
    }

    pub fn selected_action(&self) -> Option<&PluginListAction> {
        self.selected_item()?.actions.get(self.action_selected)
    }

    pub fn select_next(&mut self) {
        if self.selected + 1 < self.items.len() {
            self.selected += 1;
            self.actions_open = false;
            self.action_selected = 0;
        }
    }

    pub fn select_previous(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
            self.actions_open = false;
            self.action_selected = 0;
        }
    }

    pub fn select_rendered_item(&mut self, revision: u64, index: usize, id: &str) -> bool {
        if self.can_execute(revision) && self.items.get(index).is_some_and(|item| item.id == id) {
            self.selected = index;
            self.action_selected = 0;
            true
        } else {
            false
        }
    }

    pub fn open_actions(&mut self) {
        if self.can_execute(self.revision)
            && self
                .selected_item()
                .is_some_and(|item| !item.actions.is_empty())
        {
            self.actions_open = true;
            self.action_selected = 0;
        }
    }

    pub fn close_actions(&mut self) {
        self.actions_open = false;
        self.action_selected = 0;
    }

    pub fn select_action_next(&mut self) {
        let count = self.selected_item().map_or(0, |item| item.actions.len());
        if count > 0 {
            self.action_selected = (self.action_selected + 1) % count;
        }
    }

    pub fn select_action_previous(&mut self) {
        let count = self.selected_item().map_or(0, |item| item.actions.len());
        if count > 0 {
            self.action_selected = if self.action_selected == 0 {
                count - 1
            } else {
                self.action_selected - 1
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_protocol::web_plugin::PluginListAction;

    fn item(id: &str, title: &str) -> PluginListItem {
        PluginListItem {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            badge: None,
            icon: None,
            keywords: vec![],
            actions: vec![
                PluginListAction {
                    id: "copy".into(),
                    title: "Copy".into(),
                    icon: Some("copy".into()),
                    close_window: true,
                },
                PluginListAction {
                    id: "fill".into(),
                    title: "Fill".into(),
                    icon: Some("search".into()),
                    close_window: false,
                },
            ],
        }
    }

    #[test]
    fn web_list_model_ignores_stale_revisions_and_tracks_selection() {
        let mut model = WebListPageModel::default();
        model.begin_open("inv-1".into());
        let rev1 = model.next_query_revision();
        let rev2 = model.next_query_revision();

        assert!(!model.apply_snapshot(WebListSnapshot {
            invocation_id: "inv-1".into(),
            plugin_id: "dev.example.snippets".into(),
            command_id: "list".into(),
            title: "Snippets".into(),
            placeholder: None,
            empty_title: None,
            empty_subtitle: None,
            query: "".into(),
            revision: rev1,
            items: vec![item("old", "Old")],
        }));
        assert!(!model.apply_snapshot(WebListSnapshot {
            invocation_id: "other".into(),
            plugin_id: "dev.example.snippets".into(),
            command_id: "list".into(),
            title: "Snippets".into(),
            placeholder: None,
            empty_title: None,
            empty_subtitle: None,
            query: "".into(),
            revision: rev2,
            items: vec![item("other", "Other")],
        }));

        assert!(model.apply_snapshot(WebListSnapshot {
            invocation_id: "inv-1".into(),
            plugin_id: "dev.example.snippets".into(),
            command_id: "list".into(),
            title: "Snippets".into(),
            placeholder: Some("Filter...".into()),
            empty_title: None,
            empty_subtitle: None,
            query: "".into(),
            revision: rev2,
            items: vec![item("a", "Alpha"), item("b", "Beta")],
        }));
        assert_eq!(model.selected, 0);
        model.select_next();
        assert_eq!(model.selected_item().map(|i| i.id.as_str()), Some("b"));
        model.open_actions();
        assert!(model.actions_open);
        model.select_action_next();
        assert_eq!(model.selected_action().map(|a| a.id.as_str()), Some("fill"));
        model.select_action_next();
        assert_eq!(model.selected_action().map(|a| a.id.as_str()), Some("copy"));

        model.set_query("different".into());
        let pending = model.next_query_revision();
        assert!(model.primary_action().is_none());
        assert!(!model.select_rendered_item(rev2, 1, "b"));
        assert!(!model.select_rendered_item(pending, 1, "b"));
        assert!(model.fail("inv-1", pending, "fixture failure".into()));
        assert!(model.primary_action().is_none());
    }
}
