//! Action matching: which actions apply to the resolved contexts, and what they look like.
//!
//! Produces candidates with Context graph membership. Ordering belongs to ranking,
//! and visibility to the availability evaluator.
use super::availability;
use super::descriptor::{ActionDescriptor, ActionRegistry};
use super::group::{groups, GroupMeta};
use crate::core::context::{ContextSource, ContextValue, ResolvedContext};
use crate::core::ranking::score::{self, UsageStats};
use crate::core::search::candidate::{execution_id, Candidate, CandidateTarget};
use crate::core::search::candidate_source::{CandidateSource, SearchContext};
use crate::core::search::query::{MatchLevel, Query, SearchFields};
use crate::core::session::facts::{context_ownership, Ownership, SessionFacts};
use anywhere_protocol::*;
use std::{cell::OnceCell, sync::Arc};

pub struct ActionMatcher<'a> {
    registry: &'a ActionRegistry,
    usage: &'a dyn Fn(&str, &str) -> UsageStats,
    facts: &'a SessionFacts,
    now: i64,
    semantic: fn(&str) -> i32,
}

impl<'a> ActionMatcher<'a> {
    pub fn new(
        registry: &'a ActionRegistry,
        usage: &'a dyn Fn(&str, &str) -> UsageStats,
        facts: &'a SessionFacts,
        now: i64,
        semantic: fn(&str) -> i32,
    ) -> Self {
        Self {
            registry,
            usage,
            facts,
            now,
            semantic,
        }
    }

    pub fn registry(&self) -> &'a ActionRegistry {
        self.registry
    }
}

/// Actions reach the search pipeline through the same contract as any other source; what is
/// core about them is only that the launcher always has them.
impl CandidateSource for ActionMatcher<'_> {
    fn id(&self) -> &'static str {
        "actions"
    }

    fn candidates(&self, search: &SearchContext<'_>) -> Vec<Candidate> {
        self.match_scoped_actions_until(
            search.query,
            search.contexts,
            search.scope_id,
            search.should_continue,
        )
    }
}

impl ActionMatcher<'_> {
    /// Every action the contexts make applicable, scored but not yet ordered.
    pub fn match_actions(&self, query: &Query, contexts: &[ResolvedContext]) -> Vec<Candidate> {
        self.match_scoped_actions_until(query, contexts, None, None)
    }

    fn match_scoped_actions_until(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        scope_id: Option<&str>,
        should_continue: Option<&(dyn Fn() -> bool + Sync)>,
    ) -> Vec<Candidate> {
        let searching = !query.is_empty();
        let group_filter =
            crate::core::search::scope::group_filter(scope_id, self.facts.frontmost.as_ref());
        let grouped_finder_selection = contexts.iter().any(|context| {
            context.source == ContextSource::FinderSelection
                && matches!(&context.value, ContextValue::FileSelection(paths) if paths.len() > 1)
        });
        let roots = crate::core::context::navigation::RootIndex::new(contexts);
        let mut candidates = Vec::new();
        for (context_index, context) in contexts.iter().enumerate() {
            if should_continue.is_some_and(|check| !check()) {
                return Vec::new();
            }
            let text = match &context.value {
                ContextValue::Text(text) => text.as_ref(),
                _ => "",
            };
            let mut input_matches =
                crate::core::context::input_patterns::InputPatternMatches::new(text);
            // The collection is the user's object. Expanding selected children for
            // providers must not create an Open/Reveal row for every selected file.
            if grouped_finder_selection
                && context.source == ContextSource::FinderSelection
                && matches!(context.type_id.as_str(), FILE | DIRECTORY)
            {
                continue;
            }
            // Ownership is per context, never carried over: an input-derived object
            // must not inherit the ambient application just because an ambient context
            // was visited earlier in this loop.
            let owned_by = match context_ownership(context, self.facts) {
                Ownership::App(app) => Some(app),
                Ownership::Ambient => None,
            };
            // The qualifier depends on the context and query, not on each menu.
            // Compute it only if a title did not directly match.
            let qualified_query = OnceCell::new();
            let projection = OnceCell::new();
            let app_group = OnceCell::new();
            for (action_index, action) in self.registry.matching(context).enumerate() {
                if action_index & 31 == 0 && should_continue.is_some_and(|check| !check()) {
                    return Vec::new();
                }
                let group_id = match &context.value {
                    ContextValue::Application { bundle_id, .. }
                        if action.group_id == groups::APP =>
                    {
                        app_group
                            .get_or_init(|| groups::for_app(bundle_id))
                            .as_str()
                    }
                    _ => &action.group_id,
                };
                // The boundary is applied before query matching, availability and scoring.
                if group_filter.is_some_and(|scope| scope != group_id) {
                    continue;
                }
                // Query text becomes a Web input only through an explicit bounded
                // matcher. Generic text consumers must not receive search keywords.
                let content_match = context.type_id == TEXT
                    && match &action.executor {
                        super::descriptor::ActionExecutor::WebCommand(command) => {
                            command.matches_input(&mut input_matches)
                        }
                        _ => false,
                    };
                if let super::descriptor::ActionExecutor::WebCommand(command) = &action.executor {
                    if !content_match
                        && (command.require_input_match
                            || (context.source == ContextSource::UserInput
                                && context.type_id == TEXT))
                    {
                        continue;
                    }
                }
                let action_query = if searching && scope_id.is_none() && action.owning_app.is_some()
                {
                    // A command such as Finder's "Find" must keep its direct title match
                    // even when the same token is also a prefix of the application name.
                    if action.title_matches_word_prefix(query) {
                        query
                    } else {
                        match qualified_query
                            .get_or_init(|| qualified_app_query(query, &context.value))
                        {
                            Some(query) => query,
                            None => continue,
                        }
                    }
                } else {
                    query
                };
                let match_level = action.search().matched(action_query);
                if searching
                    && match_level.is_none()
                    && !availability::is_user_object(context)
                    && !(content_match && context.source == ContextSource::UserInput)
                {
                    continue;
                }
                // Optional content matchers narrow automatic suggestions. An explicit
                // keyword still opens the tool for editing invalid/incomplete input.
                if let super::descriptor::ActionExecutor::WebCommand(command) = &action.executor {
                    if context.type_id == TEXT
                        && !command.input_matchers.is_empty()
                        && !content_match
                        && match_level.is_none()
                    {
                        continue;
                    }
                }
                let availability =
                    availability::evaluate(&action.availability, context, self.facts);
                if !availability.is_visible() {
                    continue;
                }
                let stats = if action.executor.uses_usage() {
                    (self.usage)(&action.id, &context.type_id)
                } else {
                    Default::default()
                };
                let score = score::score(
                    match_level,
                    searching,
                    context.source,
                    (self.semantic)(&context.type_id),
                    action.base_priority,
                    stats,
                    self.now,
                );
                // Only visible rows need an owned target. Share it within this context and revision.
                let (target, detail) = projection
                    .get_or_init(|| (Arc::new(context.clone()), context.display_detail()));
                candidates.push(Candidate {
                    guard: None,
                    usage: stats,
                    presentation: CandidatePresentation {
                        localized_titles: action.localized_titles.clone(),
                        id: execution_id(
                            action,
                            &context.type_id,
                            roots.fingerprint(context_index),
                        ),
                        kind: CandidateKind::Action,
                        is_menu: action.executor.is_menu(),
                        file_kind: None,
                        title: action.title.clone(),
                        subtitle: Some(subtitle(action, context, detail)),
                        shortcut: action.shortcut.clone(),
                        icon: IconDescriptor {
                            key: action.icon.clone(),
                        },
                        score,
                        group_id: group_id.to_owned(),
                        availability,
                        command_id: Some(action.id.clone()),
                        bundle_id: None,
                        owning_app: if context.type_id == LAUNCHER_ENTRY_CONTEXT {
                            action.owning_app.clone().or_else(|| owned_by.clone())
                        } else {
                            owned_by.clone().or_else(|| action.owning_app.clone())
                        },
                        menu_path: action.menu_path.clone(),
                        context_keys: vec![roots.root_key(context_index).to_owned()],
                        execution_context_id: Some(context.id.clone()),
                        execution_target_label: Some(detail.clone()),
                        primary_action: action.primary_action,
                        section_label: Some(match &context.value {
                            ContextValue::Application { name, .. }
                                if action.owning_app.is_some() =>
                            {
                                name.clone()
                            }
                            _ => self.registry.label(&action.group_id),
                        }),
                    },
                    target: CandidateTarget::Action {
                        action: action.clone(),
                        context: Arc::clone(target),
                    },
                });
            }
        }
        candidates
    }
}

fn subtitle(action: &ActionDescriptor, context: &ResolvedContext, detail: &str) -> String {
    if !action.menu_path.is_empty() {
        return action.menu_path.join(" › ");
    }
    // Extension values are opaque plugin payloads, not human-readable labels.
    if matches!(&context.value, ContextValue::Extension(_)) {
        return action.subtitle.clone().unwrap_or_default();
    }
    match &action.subtitle {
        Some(subtitle) if detail.trim().is_empty() => subtitle.clone(),
        Some(subtitle) => format!("{subtitle} · {detail}"),
        None => detail.to_owned(),
    }
}

/// Application qualifiers narrow a command query, but app-name-only searches
/// must not surface every menu of that application.
fn qualified_app_query(query: &Query, value: &ContextValue) -> Option<Query> {
    let ContextValue::Application {
        name, bundle_id, ..
    } = value
    else {
        return Some(query.clone());
    };
    let fields = SearchFields::new(
        name,
        &[],
        &[
            bundle_id.clone(),
            bundle_id.rsplit('.').next().unwrap_or(bundle_id).into(),
        ],
    );
    let mut qualifying = std::collections::HashSet::new();
    let check = |token: &str| {
        matches!(
            fields.matched(&Query::parse(token)),
            Some(MatchLevel::Exact | MatchLevel::Prefix | MatchLevel::WordPrefix)
        )
    };
    for token in query.dedup_tokens() {
        if check(token) {
            qualifying.insert(token);
        }
    }
    if let Some(tail_start) = query.overflow_tail_start() {
        let mut tail_seen = std::collections::HashSet::new();
        for token in query.normalized_query[tail_start..].split_whitespace() {
            if !qualifying.contains(token) && tail_seen.insert(token) && check(token) {
                qualifying.insert(token);
            }
        }
    }
    if qualifying.is_empty() {
        return Some(query.clone());
    }
    let remaining: Vec<&str> = query
        .tokens()
        .filter(|token| !qualifying.contains(token))
        .collect();
    if remaining.is_empty() {
        None
    } else {
        Some(Query::parse(&remaining.join(" ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::action::availability::AvailabilityRule;
    use crate::core::action::bundle::ActionSpec;
    use crate::core::action::handler::{ActionHandler, ExecutionOutput};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Noop;
    impl ActionHandler for Noop {
        fn execute(
            &self,
            _: &ResolvedContext,
            _: &dyn anywhere_platform::Platform,
        ) -> anyhow::Result<ExecutionOutput> {
            Ok(ExecutionOutput::dismiss())
        }
    }

    #[test]
    fn action_matcher_aborts_when_cancelled_mid_matching() {
        let mut registry = ActionRegistry::default();
        for index in 0..80 {
            let id = Box::leak(format!("test.action.{index}").into_boxed_str());
            let title = Box::leak(format!("Run Action {index}").into_boxed_str());
            registry
                .register(
                    ActionSpec {
                        localized_titles: &[],
                        id,
                        title,
                        accepts: TEXT,
                        handler: &Noop,
                        availability: AvailabilityRule::Enabled,
                        base_priority: 0,
                        icon: "copy",
                        aliases: &[],
                        keywords: &[],
                        primary_action: false,
                    }
                    .descriptor("test"),
                )
                .unwrap();
        }
        let context = ResolvedContext::new(
            TEXT,
            ContextValue::Text("hello".into()),
            ContextSource::UserInput,
            "fixture",
        );
        let facts = SessionFacts::default();
        let no_usage = |_: &str, _: &str| UsageStats::default();
        let matcher = ActionMatcher::new(&registry, &no_usage, &facts, 0, |_| 0);
        let checks = std::sync::atomic::AtomicUsize::new(0);
        let cancelled = AtomicBool::new(false);
        let candidates = matcher.match_scoped_actions_until(
            &Query::parse("action"),
            &[context],
            None,
            Some(&|| {
                if checks.fetch_add(1, Ordering::Relaxed) >= 2 {
                    cancelled.store(true, Ordering::Relaxed);
                    false
                } else {
                    true
                }
            }),
        );
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(candidates.is_empty());
    }

    #[test]
    fn qualified_app_query_deduplicates_repeated_tokens() {
        let app = ContextValue::Application {
            name: "Safari".into(),
            bundle_id: "com.apple.Safari".into(),
        };
        let repeated_miss = Query::parse(&"copy ".repeat(500));
        let unchanged = qualified_app_query(&repeated_miss, &app).unwrap();
        assert_eq!(unchanged.normalized_query, repeated_miss.normalized_query);

        let repeated_app = Query::parse(&format!("{} reload {}", "safari ".repeat(100), "safari"));
        let filtered = qualified_app_query(&repeated_app, &app).unwrap();
        assert_eq!(filtered.normalized_query, "reload");
    }
}
