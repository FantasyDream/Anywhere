//! Bounded QuickJS-backed native list commands (`PluginRuntime::List`).
//! Filtering runs read-only against the broker; item actions reuse the explicit
//! Background execution grant and usage tracking.
use super::{
    background_action::{source, BackgroundFeedback},
    background_runtime::BackgroundFailure,
    WebDocumentBinding,
};
use crate::{
    application::Application,
    core::search::query::{Query, SearchFields},
};
use anyhow::{ensure, Result};
use anywhere_protocol::web_plugin::{
    PluginListAction, PluginListItem, PluginListResponse, PluginRuntime, WebListActionOutcome,
    WebListSnapshot, COMMAND_ICONS, MAX_LIST_ACTIONS, MAX_LIST_ITEMS,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

struct ListTurnGuard {
    service: Arc<Mutex<super::WebPluginService>>,
    binding: WebDocumentBinding,
}

impl Drop for ListTurnGuard {
    fn drop(&mut self) {
        let mut service = crate::core::sync::lock_for_revoke(&self.service, "web_plugins");
        service.release_turn(&self.binding);
    }
}

impl Application {
    pub async fn query_web_list(
        &self,
        invocation_id: &str,
        query: &str,
        revision: u64,
    ) -> Result<WebListSnapshot> {
        let turn = {
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
            let invocation = web
                .invocations
                .get_mut(invocation_id)
                .ok_or_else(|| anyhow::anyhow!("Web list invocation expired"))?;
            ensure!(
                invocation
                    .list_revision
                    .is_none_or(|current| revision > current),
                "Web list query superseded"
            );
            invocation.list_revision = Some(revision);
            invocation.list_snapshot = None;
            ensure!(
                query.len() <= 512 && !query.chars().any(char::is_control),
                "invalid list query"
            );
            web.bind_list(invocation_id)?
        };
        let guard = ListTurnGuard {
            service: self.web_plugins.clone(),
            binding: turn.binding.clone(),
        };
        let payload = json!({
            "mode": "query",
            "query": query,
            "invocation": turn.invocation_input,
        });
        let raw = self
            .run_entrypoint(&guard.binding, PluginRuntime::List, Some(payload), true)
            .await?;
        let response = parse_list_response(raw).inspect_err(|error| {
            if let Ok(web) = self.web_plugins.lock() {
                web.diagnostics
                    .record(&turn.plugin_id, &turn.command_id, *error);
            }
        })?;
        let items = order_list_items(response.items, query);
        let snapshot = WebListSnapshot {
            invocation_id: invocation_id.to_owned(),
            plugin_id: turn.plugin_id,
            command_id: turn.command_id,
            title: turn.title,
            placeholder: response.placeholder,
            empty_title: response.empty_title,
            empty_subtitle: response.empty_subtitle,
            query: query.to_owned(),
            revision,
            items,
        };
        let mut web = self
            .web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
        web.authorize(&guard.binding, source(&guard.binding))?;
        let invocation = web
            .invocations
            .get_mut(invocation_id)
            .ok_or_else(|| anyhow::anyhow!("Web list invocation expired"))?;
        ensure!(
            invocation.list_revision == Some(revision),
            "Web list query superseded"
        );
        invocation.list_snapshot = Some(snapshot.clone());
        Ok(snapshot)
    }

    pub async fn execute_web_list_action(
        &self,
        invocation_id: &str,
        revision: u64,
        item_id: &str,
        action_id: &str,
    ) -> Result<WebListActionOutcome> {
        let (turn, query) = {
            let mut web = self
                .web_plugins
                .lock()
                .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
            let snapshot = web
                .invocations
                .get(invocation_id)
                .and_then(|invocation| invocation.list_snapshot.as_ref())
                .filter(|snapshot| snapshot.revision == revision)
                .ok_or_else(|| {
                    anyhow::anyhow!("Web list results changed; select an action again")
                })?;
            snapshot
                .items
                .iter()
                .find(|item| item.id == item_id)
                .and_then(|item| item.actions.iter().find(|action| action.id == action_id))
                .ok_or_else(|| anyhow::anyhow!("Web list action is unavailable"))?;
            let query = snapshot.query.clone();
            (web.bind_list(invocation_id)?, query)
        };
        let guard = ListTurnGuard {
            service: self.web_plugins.clone(),
            binding: turn.binding.clone(),
        };
        let payload = json!({
            "mode": "action",
            "query": query,
            "itemId": item_id,
            "actionId": action_id,
            "invocation": turn.invocation_input,
        });
        let raw = self
            .run_entrypoint(&guard.binding, PluginRuntime::List, Some(payload), false)
            .await?;
        self.web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?
            .authorize(&guard.binding, source(&guard.binding))?;
        let feedback = BackgroundFeedback::parse(raw).inspect_err(|&error| {
            if let Ok(web) = self.web_plugins.lock() {
                web.diagnostics
                    .record(&turn.plugin_id, &turn.command_id, error);
            }
        })?;
        self.resolver
            .history
            .lock()
            .map_err(|_| anyhow::anyhow!("history lock poisoned"))?
            .record(
                &turn.usage.action_id,
                &turn.usage.context_type,
                &turn.usage.source_app,
                crate::application::session_runtime::now(),
            )?;
        let message = feedback
            .message
            .filter(|message| !message.trim().is_empty());
        Ok(WebListActionOutcome {
            close_window: feedback.close_window.unwrap_or(message.is_none()),
            message,
        })
    }

    pub fn close_web_list(&self, invocation_id: &str) -> Result<()> {
        let mut web = self
            .web_plugins
            .lock()
            .map_err(|_| anyhow::anyhow!("plugin service unavailable"))?;
        web.close_invocation(invocation_id);
        Ok(())
    }
}

fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn validate_optional_text(value: Option<&str>, max: usize) -> Result<(), BackgroundFailure> {
    if let Some(text) = value {
        if text.trim().is_empty() || text.len() > max || text.chars().any(char::is_control) {
            return Err(BackgroundFailure::InvalidReturn);
        }
    }
    Ok(())
}

fn parse_list_response(value: Value) -> Result<PluginListResponse, BackgroundFailure> {
    if !value.is_object() {
        return Err(BackgroundFailure::InvalidReturn);
    }
    let response: PluginListResponse =
        serde_json::from_value(value).map_err(|_| BackgroundFailure::InvalidReturn)?;
    validate_optional_text(response.placeholder.as_deref(), 120)?;
    validate_optional_text(response.empty_title.as_deref(), 120)?;
    validate_optional_text(response.empty_subtitle.as_deref(), 200)?;
    if response.items.len() > MAX_LIST_ITEMS {
        return Err(BackgroundFailure::InvalidReturn);
    }
    let mut item_ids = BTreeSet::new();
    for item in &response.items {
        validate_item(item, &mut item_ids)?;
    }
    Ok(response)
}

fn validate_item(
    item: &PluginListItem,
    item_ids: &mut BTreeSet<String>,
) -> Result<(), BackgroundFailure> {
    if !label(&item.id, 160)
        || !item_ids.insert(item.id.clone())
        || !label(&item.title, 200)
        || item.keywords.len() > 8
        || item.actions.len() > MAX_LIST_ACTIONS
    {
        return Err(BackgroundFailure::InvalidReturn);
    }
    validate_optional_text(item.subtitle.as_deref(), 300)?;
    validate_optional_text(item.badge.as_deref(), 40)?;
    if let Some(icon) = item.icon.as_deref() {
        if !COMMAND_ICONS.contains(&icon) {
            return Err(BackgroundFailure::InvalidReturn);
        }
    }
    for keyword in &item.keywords {
        if !label(keyword, 80) {
            return Err(BackgroundFailure::InvalidReturn);
        }
    }
    let mut action_ids = BTreeSet::new();
    for action in &item.actions {
        validate_action(action, &mut action_ids)?;
    }
    Ok(())
}

fn validate_action(
    action: &PluginListAction,
    action_ids: &mut BTreeSet<String>,
) -> Result<(), BackgroundFailure> {
    if !label(&action.id, 64) || !action_ids.insert(action.id.clone()) || !label(&action.title, 100)
    {
        return Err(BackgroundFailure::InvalidReturn);
    }
    if let Some(icon) = action.icon.as_deref() {
        if !COMMAND_ICONS.contains(&icon) {
            return Err(BackgroundFailure::InvalidReturn);
        }
    }
    Ok(())
}

fn order_list_items(items: Vec<PluginListItem>, query: &str) -> Vec<PluginListItem> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return items;
    }
    let parsed = Query::parse(trimmed);
    let mut scored: Vec<_> = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let mut aliases = Vec::new();
            if let Some(subtitle) = &item.subtitle {
                aliases.push(subtitle.clone());
            }
            let level = SearchFields::new(&item.title, &aliases, &item.keywords).matched(&parsed);
            (level, index, item)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_response_validation_enforces_bounds_and_unique_identifiers() {
        let valid = json!({
            "placeholder": "Filter snippets",
            "items": [{
                "id": "git-status",
                "title": "git status -sb",
                "subtitle": "Compact branch status",
                "badge": "Git",
                "icon": "code",
                "keywords": ["gs", "status"],
                "actions": [
                    {"id": "copy", "title": "Copy", "icon": "copy", "closeWindow": true},
                    {"id": "paste", "title": "Insert Query", "icon": "search"}
                ]
            }]
        });
        assert!(parse_list_response(valid).is_ok());

        // Duplicate item IDs fail closed.
        let duplicate = json!({
            "items": [
                {"id": "dup", "title": "One"},
                {"id": "dup", "title": "Two"}
            ]
        });
        assert!(parse_list_response(duplicate).is_err());

        // Unknown icon fails validation.
        let bad_icon = json!({
            "items": [
                {"id": "a", "title": "A", "icon": "evil_script"}
            ]
        });
        assert!(parse_list_response(bad_icon).is_err());

        // Ordering prioritizes exact/prefix matches while keeping unmatched items returned by JS.
        let parsed = Query::parse("amend");
        assert!(parsed.tokens.len() == 1);
        let ordered = order_list_items(
            vec![
                PluginListItem {
                    id: "first".into(),
                    title: "git log --oneline".into(),
                    subtitle: None,
                    badge: None,
                    icon: None,
                    keywords: vec![],
                    actions: vec![],
                },
                PluginListItem {
                    id: "second".into(),
                    title: "git commit --amend".into(),
                    subtitle: None,
                    badge: None,
                    icon: None,
                    keywords: vec![],
                    actions: vec![],
                },
            ],
            "amend",
        );
        assert_eq!(ordered[0].id, "second");
        assert_eq!(ordered[1].id, "first");
    }

    #[tokio::test]
    async fn list_command_launches_host_view_enforces_read_only_query_and_runs_actions() {
        use crate::application::LauncherApplication;
        use crate::core::action::descriptor::ActionRegistry;
        use crate::core::ranking::usage::MemoryUsage;
        use anywhere_protocol::{web_plugin::WebPlatform, HostView, InputMode};
        use std::io::{Cursor, Write};
        use zip::{write::SimpleFileOptions, ZipWriter};

        let dir = tempfile::tempdir().unwrap();
        let js = r#"
function hostCall(method, params) {
  const raw = __anywhereInvoke(method, JSON.stringify(params ?? {}));
  const res = JSON.parse(raw);
  if (res.error) throw res.error;
  return res.value;
}
export async function snippets(ctx) {
  if (ctx.mode === 'query') {
    let blocked = false;
    try { hostCall('clipboard.writeText', { text: 'sneaky' }); } catch (e) { blocked = e.code === 'PERMISSION_DENIED'; }
    if (!blocked) throw new Error('expected read-only query');
    const items = [
      { id: 's1', title: 'git log --oneline', subtitle: 'Compact git log', badge: 'Git', icon: 'code', actions: [{ id: 'copy', title: 'Copy', icon: 'copy', closeWindow: true }] },
      { id: 's2', title: 'git commit --amend --no-edit', subtitle: 'Amend commit', badge: 'Git', icon: 'code', keywords: ['amend'], actions: [{ id: 'copy', title: 'Copy', icon: 'copy', closeWindow: true }] }
    ].filter(item => !ctx.query || item.title.includes(ctx.query) || (item.keywords || []).some(k => k.includes(ctx.query)));
    return { placeholder: 'Filter snippets...', items };
  }
  if (ctx.mode === 'action' && ctx.actionId === 'copy' && ctx.itemId === 's2') {
    hostCall('clipboard.writeText', { text: 'git commit --amend --no-edit' });
    return { message: 'Copied snippet', closeWindow: false };
  }
  return { message: 'Unknown action', closeWindow: false };
}
"#;
        let manifest = json!({
            "schemaVersion": 1,
            "id": "dev.example.snippets",
            "name": "Snippets",
            "version": "1.0.0",
            "apiVersion": "2",
            "platforms": ["macos"],
            "background": { "entry": "dist/background.js", "resolvers": [] },
            "permissions": [
                { "name": "clipboard.writeText" }
            ],
            "commands": [{
                "id": "list",
                "title": "Snippets",
                "keywords": ["snip"],
                "runtime": "list",
                "entrypoint": "snippets"
            }]
        });
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in [
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
            ("dist/background.js", js.as_bytes().to_vec()),
        ] {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(&bytes).unwrap();
        }
        let pkg = anywhere_plugin::web::VerifiedWebPackage::read(Cursor::new(
            zip.finish().unwrap().into_inner(),
        ))
        .unwrap();

        let platform =
            Arc::new(crate::application::web_plugins::broker_tests::ClipboardPort::default());
        let app = Application::new(
            platform.clone(),
            ActionRegistry::default(),
            Box::<MemoryUsage>::default(),
            vec![],
        );
        let _store =
            crate::application::web_plugins::background_tests::install(&app, dir.path(), &pkg);

        let session = app.activate().await.unwrap().unwrap();
        app.update_context_input(
            session.session_id,
            "snip".into(),
            1,
            None,
            InputMode::Search,
        )
        .await
        .unwrap();
        let state = app.latest_state(session.session_id).unwrap();
        let row = state
            .candidates
            .iter()
            .find(|c| c.command_id.as_deref() == Some("web:dev.example.snippets:list"))
            .expect("list command candidate");
        let executed = app
            .execute(session.session_id, 1, row.id.clone())
            .await
            .unwrap();
        let Some(HostView::WebList { invocation_id }) = executed.view else {
            panic!("expected HostView::WebList");
        };
        assert!(app
            .bind_web_document(&invocation_id, WebPlatform::Macos)
            .is_err());

        let snap = app
            .query_web_list(&invocation_id, "amend", 1)
            .await
            .unwrap();
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].id, "s2");
        assert!(platform.writes.lock().unwrap().is_empty());

        assert!(app
            .execute_web_list_action(&invocation_id, 1, "s1", "copy")
            .await
            .is_err());
        assert!(app
            .execute_web_list_action(&invocation_id, 1, "s2", "pin")
            .await
            .is_err());
        app.query_web_list(&invocation_id, "amend", 3)
            .await
            .unwrap();
        assert!(app.query_web_list(&invocation_id, "git", 2).await.is_err());
        assert!(app
            .execute_web_list_action(&invocation_id, 1, "s2", "copy")
            .await
            .is_err());
        assert!(platform.writes.lock().unwrap().is_empty());

        let outcome = app
            .execute_web_list_action(&invocation_id, 3, "s2", "copy")
            .await
            .unwrap();
        assert_eq!(outcome.message.as_deref(), Some("Copied snippet"));
        assert!(!outcome.close_window);
        assert_eq!(
            platform.writes.lock().unwrap().as_slice(),
            ["git commit --amend --no-edit"]
        );

        app.close_web_list(&invocation_id).unwrap();
        assert!(app.query_web_list(&invocation_id, "", 4).await.is_err());
    }
}
