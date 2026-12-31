//! Text actions offered as a last resort.
//!
//! The built-in text actions (a plugin's "search the web", for instance) stay reachable
//! when the query matched none of their own searchable fields. They are a fallback source,
//! appended after ranking so they can never displace a real query match or a typed-object
//! action.
use crate::core::action::availability;
use crate::core::action::descriptor::ActionRegistry;
use crate::core::action::group::GroupMeta;
use crate::core::context::{ContextSource, ContextValue, ResolvedContext};
use crate::core::ranking::score;
use crate::core::search::candidate::{
    compare_candidates, execution_id, Candidate, CandidateTarget,
};
use crate::core::search::candidate_source::{CandidateSource, SearchContext, SourceStage};
use crate::core::search::query::Query;
use crate::core::session::facts::SessionFacts;
use anywhere_protocol::*;
use std::{cell::OnceCell, collections::HashSet, sync::Arc};

pub struct TextFallbackSource<'a> {
    pub registry: &'a ActionRegistry,
    pub facts: &'a SessionFacts,
}

impl CandidateSource for TextFallbackSource<'_> {
    fn id(&self) -> &'static str {
        "fallback"
    }

    fn stage(&self) -> SourceStage {
        SourceStage::Fallback
    }

    fn candidates(&self, search: &SearchContext<'_>) -> Vec<Candidate> {
        self.build(search.query, &[], search.scope_id)
    }

    fn contribute(&self, search: &SearchContext<'_>, existing: &[Candidate]) -> Vec<Candidate> {
        if search.query.is_empty() {
            return Vec::new();
        }
        self.build(search.query, existing, search.scope_id)
    }
}

impl TextFallbackSource<'_> {
    fn build(
        &self,
        query: &Query,
        existing: &[Candidate],
        scope_id: Option<&str>,
    ) -> Vec<Candidate> {
        let group_filter = super::scope::group_filter(scope_id, self.facts.frontmost.as_ref());
        let projection = OnceCell::new();
        let ranked = OnceCell::new();
        let mut fallbacks = self
            .registry
            .matching_type(TEXT)
            // Web input matchers run in the ranked ActionMatcher. Never send arbitrary
            // unmatched query text to a Web workspace through the fallback path.
            .filter(|action| {
                !matches!(
                    action.executor,
                    crate::core::action::descriptor::ActionExecutor::WebCommand(_)
                )
            })
            .filter(|action| group_filter.is_none_or(|group| group == action.group_id))
            .filter(|action| {
                // Avoid allocating an index when no native fallback applies or
                // there are only a handful of ranked rows.
                let ids = || {
                    existing
                        .iter()
                        .filter_map(|row| row.presentation.command_id.as_deref())
                };
                if existing.len() <= 16 {
                    !ids().any(|id| id == action.id)
                } else {
                    !ranked
                        .get_or_init(|| ids().collect::<HashSet<_>>())
                        .contains(action.id.as_str())
                }
            })
            .filter_map(|action| {
                let (context, fingerprint, detail) = projection.get_or_init(|| {
                    let context = Arc::new(ResolvedContext::new(
                        TEXT,
                        ContextValue::Text(query.raw_input.as_str().into()),
                        ContextSource::UserInput,
                        "core.text_fallback",
                    ));
                    let fingerprint = context.value.identity_fingerprint();
                    let detail = context.display_detail();
                    (context, fingerprint, detail)
                });
                let availability =
                    availability::evaluate(&action.availability, context, self.facts);
                if !availability.is_visible() {
                    return None;
                }
                let level = action.search().matched(query);
                Some(Candidate {
                    guard: None,
                    usage: Default::default(),
                    presentation: CandidatePresentation {
                        localized_titles: action.localized_titles.clone(),
                        shortcut: None,
                        id: execution_id(action, TEXT, *fingerprint),
                        kind: CandidateKind::Action,
                        is_menu: false,
                        file_kind: None,
                        title: action.title.clone(),
                        subtitle: Some(detail.clone()),
                        icon: IconDescriptor {
                            key: action.icon.clone(),
                        },
                        score: score::fallback_score(level, action.base_priority),
                        group_id: action.group_id.clone(),
                        availability,
                        command_id: Some(action.id.clone()),
                        bundle_id: None,
                        owning_app: None,
                        menu_path: action.menu_path.clone(),
                        context_keys: Vec::new(),
                        execution_context_id: None,
                        execution_target_label: None,
                        primary_action: action.primary_action,
                        section_label: Some(self.registry.label(&action.group_id)),
                    },
                    target: CandidateTarget::Action {
                        action: action.clone(),
                        context: Arc::clone(context),
                    },
                })
            })
            .collect::<Vec<_>>();
        fallbacks.sort_by(compare_candidates);
        fallbacks
    }
}
