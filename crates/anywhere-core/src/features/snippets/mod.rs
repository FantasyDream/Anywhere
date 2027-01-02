//! Built-in reusable text snippets with template variable expansion and bounded local storage.
pub mod service;
pub mod template;

use crate::{
    core::{
        action::{
            availability::AvailabilityRule,
            descriptor::{ActionDefinition, ActionExecutor, ActionRegistry},
            handler::{ActionHandler, ActionHandlerRef, ExecutionOutput},
            matcher::ActionMatcher,
        },
        context::{ContextSource, ContextValue, ResolvedContext},
        search::{
            candidate::Candidate,
            candidate_source::{CandidateSource, SearchContext},
            query::{Query, SearchFields},
        },
    },
    features::{
        contribution::FeatureContribution, descriptor::FeatureDescriptor,
        services::FeatureServices, BuiltinFeature, FeatureBindings,
    },
};
use anyhow::{ensure, Result};
use anywhere_platform::Platform;
use anywhere_protocol::{extension::ExtensionCapability as Capability, TEXT};
use service::SnippetsService;
use std::sync::Arc;

pub const COPY: &str = "core.snippets.copy";
pub const SAVE: &str = "core.snippets.save";
pub const DELETE: &str = "core.snippets.delete";
const SNIPPET_ID_CONTEXT: &str = "core.snippets.item";
const SNIPPET_DRAFT_CONTEXT: &str = "core.snippets.draft";

pub struct Feature;

pub const DESCRIPTOR: FeatureDescriptor = FeatureDescriptor::new(
    "snippets",
    "Snippets",
    &[Capability::Storage, Capability::ClipboardWrite],
);

pub fn descriptor() -> &'static FeatureDescriptor {
    &DESCRIPTOR
}

enum Operation {
    Copy,
    Save,
    Delete,
}

struct SnippetAction {
    store: Arc<SnippetsService>,
    operation: Operation,
}

impl ActionHandler for SnippetAction {
    fn binding_policy(&self) -> crate::core::action::identity::BindingPolicy {
        use crate::core::action::identity::BindingPolicy;
        if matches!(self.operation, Operation::Save) {
            BindingPolicy::Persistent
        } else {
            BindingPolicy::Unavailable {
                reason: "Select a snippet from global search.",
            }
        }
    }

    fn execute(
        &self,
        context: &ResolvedContext,
        platform: &dyn Platform,
    ) -> Result<ExecutionOutput> {
        let raw = context.value.shared_text();
        match self.operation {
            Operation::Copy => {
                let snippet = self
                    .store
                    .get(&raw)?
                    .ok_or_else(|| anyhow::anyhow!("snippet no longer exists"))?;
                let expanded = template::expand_template(&snippet.body, || {
                    platform.clipboard_text().ok().flatten()
                });
                crate::features::host_services::for_feature(descriptor(), platform)?
                    .copy_text(&expanded)?;
                Ok(ExecutionOutput::dismiss())
            }
            Operation::Save => {
                if context.type_id == SNIPPET_DRAFT_CONTEXT {
                    let draft: QuickDraftPayload = serde_json::from_str(&raw)?;
                    self.store.save(&draft.title, &draft.keyword, &draft.body)?;
                } else {
                    let body = raw.trim();
                    ensure!(!body.is_empty(), "selected text is empty");
                    let title = derive_title_from_text(body);
                    let keyword = title
                        .split_whitespace()
                        .next()
                        .unwrap_or(&title)
                        .to_ascii_lowercase();
                    self.store.save(&title, &keyword, body)?;
                }
                Ok(ExecutionOutput::dismiss())
            }
            Operation::Delete => {
                self.store.delete(&raw)?;
                Ok(ExecutionOutput::dismiss())
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct QuickDraftPayload {
    title: String,
    keyword: String,
    body: String,
}

fn derive_title_from_text(body: &str) -> String {
    let first_line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Snippet");
    let mut title: String = first_line.chars().take(48).collect();
    if first_line.chars().count() > 48 {
        title.push('…');
    }
    title
}

fn definition(
    id: &str,
    title: &str,
    zh_title: &str,
    accepts: &[&str],
    handler: SnippetAction,
) -> ActionDefinition {
    ActionDefinition {
        localized_titles: [("zh".into(), zh_title.into())].into(),
        id: id.into(),
        title: title.into(),
        subtitle: None,
        shortcut: None,
        accepts: accepts
            .iter()
            .map(|type_id| anywhere_protocol::ContextMatcher {
                type_id: (*type_id).into(),
            })
            .collect(),
        executor: ActionExecutor::Native(ActionHandlerRef::owned(handler)),
        availability: AvailabilityRule::Enabled,
        base_priority: 15,
        icon: "snippet".into(),
        group_id: "tools".into(),
        aliases: vec![
            "snippet".into(),
            "snippets".into(),
            "片段".into(),
            "模板".into(),
        ],
        keywords: vec!["text".into(), "template".into(), "常用片段".into()],
        owning_app: None,
        menu_path: vec![],
        primary_action: matches!(id, COPY),
        search_title: None,
    }
}

impl BuiltinFeature for Feature {
    fn descriptor(&self) -> &'static FeatureDescriptor {
        descriptor()
    }

    fn contribution(&self) -> FeatureContribution {
        FeatureContribution::new(self.descriptor().id, vec![], vec![])
    }

    fn bind_services(&self, services: &mut FeatureServices) -> Result<FeatureBindings> {
        let store = services.snippets();
        let actions = vec![
            definition(
                COPY,
                "Copy Snippet",
                "复制片段",
                &[SNIPPET_ID_CONTEXT],
                SnippetAction {
                    store: store.clone(),
                    operation: Operation::Copy,
                },
            ),
            definition(
                SAVE,
                "Save as Snippet",
                "保存为常用片段",
                &[TEXT, SNIPPET_DRAFT_CONTEXT],
                SnippetAction {
                    store: store.clone(),
                    operation: Operation::Save,
                },
            ),
            definition(
                DELETE,
                "Delete Snippet",
                "删除片段",
                &[SNIPPET_ID_CONTEXT],
                SnippetAction {
                    store: store.clone(),
                    operation: Operation::Delete,
                },
            ),
        ];
        let mut registry = ActionRegistry::default();
        for action in &actions {
            registry.register_owned(action.clone(), Some(descriptor().id))?;
        }
        Ok(FeatureBindings {
            actions,
            sources: crate::core::search::candidate_source::SourceSet {
                synchronous: vec![Arc::new(SnippetSource { store, registry })],
                ..Default::default()
            },
        })
    }
}

struct SnippetSource {
    store: Arc<SnippetsService>,
    registry: ActionRegistry,
}

impl CandidateSource for SnippetSource {
    fn id(&self) -> &'static str {
        "snippets"
    }

    fn candidates(&self, search: &SearchContext<'_>) -> Vec<Candidate> {
        if search.scope_id.is_some() || search.query.is_empty() {
            return vec![];
        }
        let raw = &search.query.raw_input;
        let ranking = search.ranking;
        let matcher = ActionMatcher::new(
            &self.registry,
            ranking.usage,
            ranking.facts,
            ranking.now,
            |_| 0,
        );

        if let Some(draft) = template::parse_quick_add(raw) {
            let Ok(encoded) = serde_json::to_string(&QuickDraftPayload {
                title: draft.title.clone(),
                keyword: draft.keyword.clone(),
                body: draft.body.clone(),
            }) else {
                return vec![];
            };
            let context = ResolvedContext::new(
                SNIPPET_DRAFT_CONTEXT,
                ContextValue::Text(encoded.into()),
                ContextSource::UserInput,
                "snippets",
            );
            let mut results = matcher
                .match_actions(&Query::parse(""), &[context])
                .into_iter()
                .filter(|c| c.presentation.command_id.as_deref() == Some(SAVE))
                .collect::<Vec<_>>();
            let preview = single_line_preview(&draft.body);
            for candidate in &mut results {
                candidate.presentation.title = format!("Save Snippet: {}", draft.title);
                candidate.presentation.subtitle = Some(preview.clone());
                candidate.presentation.score = 1_900_000.0;
                candidate.presentation.primary_action = true;
                candidate.presentation.section_label = Some("Snippets".into());
            }
            return results;
        }

        let delete_filter = template::parse_quick_delete(raw);
        let items = self.store.list().unwrap_or_default();
        if items.is_empty() {
            return vec![];
        }
        let target_command = if delete_filter.is_some() {
            DELETE
        } else {
            COPY
        };
        let filter_query = delete_filter.map(Query::parse);
        let active_query = filter_query.as_ref().unwrap_or(search.query);

        let mut results = Vec::new();
        for snippet in items {
            let level = if active_query.is_empty() {
                None
            } else {
                SearchFields::new(
                    &snippet.title,
                    &[snippet.keyword.clone(), snippet.body.clone()],
                    &[
                        "snippet".into(),
                        "snip".into(),
                        "片段".into(),
                        "模板".into(),
                    ],
                )
                .matched(active_query)
            };
            if !active_query.is_empty() && level.is_none() {
                continue;
            }
            let context = ResolvedContext::new(
                SNIPPET_ID_CONTEXT,
                ContextValue::Text(snippet.id.clone().into()),
                ContextSource::UserInput,
                "snippets",
            );
            let exact_keyword = !snippet.keyword.is_empty()
                && snippet
                    .keyword
                    .eq_ignore_ascii_case(active_query.raw_input.trim());
            let preview = single_line_preview(&snippet.body);
            for mut candidate in matcher
                .match_actions(&Query::parse(""), &[context])
                .into_iter()
                .filter(|c| c.presentation.command_id.as_deref() == Some(target_command))
            {
                candidate.presentation.title = if target_command == DELETE {
                    format!("Delete Snippet: {}", snippet.title)
                } else {
                    snippet.title.clone()
                };
                candidate.presentation.subtitle = Some(if snippet.keyword.is_empty() {
                    preview.clone()
                } else {
                    format!("{} · {}", snippet.keyword, preview)
                });
                candidate.presentation.score = if exact_keyword {
                    1_500_000.0
                } else {
                    crate::core::ranking::score::score(
                        level,
                        true,
                        ContextSource::UserInput,
                        0,
                        0,
                        (ranking.usage)(target_command, SNIPPET_ID_CONTEXT),
                        ranking.now,
                    )
                };
                candidate.presentation.primary_action = target_command == COPY;
                candidate.presentation.section_label = Some("Snippets".into());
                results.push(candidate);
            }
        }
        results
    }
}

fn single_line_preview(body: &str) -> String {
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = flat.chars().take(96).collect();
    if flat.chars().count() > 96 {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::search::candidate_source::SourceRanking;
    use crate::persistence::module_storage::ModuleStorageHost;

    #[test]
    fn quick_add_search_and_delete_flow_works_with_memory_storage() {
        let host = ModuleStorageHost::memory().unwrap();
        let storage = host.bind("snippets").unwrap();
        let mut services = FeatureServices::new(Err("unused".into()));
        services.refresh_snippets(Ok(storage)).unwrap();
        let bindings = Feature.bind_services(&mut services).unwrap();
        let source = &bindings.sources.synchronous[0];

        let add_query = Query::parse("snip+ standup = Daily ({date})");
        let add_rows = source.candidates(&SearchContext {
            query: &add_query,
            contexts: &[],
            scope_id: None,
            ranking: SourceRanking::default(),
            should_continue: None,
        });
        assert_eq!(add_rows.len(), 1);
        assert_eq!(add_rows[0].presentation.command_id.as_deref(), Some(SAVE));

        services
            .snippets()
            .save("standup", "standup", "Daily ({date})")
            .unwrap();
        let search_query = Query::parse("standup");
        let rows = source.candidates(&SearchContext {
            query: &search_query,
            contexts: &[],
            scope_id: None,
            ranking: SourceRanking::default(),
            should_continue: None,
        });
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].presentation.command_id.as_deref(), Some(COPY));
        assert_eq!(rows[0].presentation.title, "standup");

        let del_query = Query::parse("snip- standup");
        let del_rows = source.candidates(&SearchContext {
            query: &del_query,
            contexts: &[],
            scope_id: None,
            ranking: SourceRanking::default(),
            should_continue: None,
        });
        assert_eq!(del_rows.len(), 1);
        assert_eq!(del_rows[0].presentation.command_id.as_deref(), Some(DELETE));
    }
}
