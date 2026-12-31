//! The search pipeline: gather, rank and deduplicate candidates from every source.
//!
//! It knows nothing about what a source contains. Applications, actions and text fallbacks
//! are all `CandidateSource`s, so adding a new kind of result — files, clipboard entries,
//! history — is a new source and a registration, not a branch here.
use super::candidate::{
    compare_candidates, compare_empty_query_candidates, deduplicate_actions, CandidateSet,
};
use super::candidate_source::{CandidateSource, SearchContext, SourceStage};
use super::fallback::TextFallbackSource;
use super::query::Query;
use crate::core::action::descriptor::ActionRegistry;
use crate::core::action::matcher::ActionMatcher;
use crate::core::context::ResolvedContext;
use crate::core::ranking::score::UsageStats;
use crate::core::session::facts::SessionFacts;
use std::time::Instant;

pub struct SearchEngine<'a> {
    /// `(action_id, context_type)` usage, scoped to the current foreground app.
    pub usage: &'a dyn Fn(&str, &str) -> UsageStats,
    pub facts: &'a SessionFacts,
    pub now: i64,
}

/// Action matching plus text fallback, the two sources every search always has.
///
/// Extra sources (application index, later files) are passed into [`search`](Self::search).
/// Ranked sources named `actions` are timed as `matcher_us`; the rest as `sources_us`.
pub struct ActionSearch<'a> {
    engine: SearchEngine<'a>,
    matcher: ActionMatcher<'a>,
    fallback: TextFallbackSource<'a>,
}

impl<'a> ActionSearch<'a> {
    /// Reuse immutable empty-query action offers while still gathering the
    /// current extra sources and applying the ordinary scope/ranking pipeline.
    pub(crate) fn search_cached_empty(
        &self,
        contexts: &[ResolvedContext],
        extra: &[&dyn CandidateSource],
        scope_id: Option<&str>,
        offers: &[super::candidate::Candidate],
    ) -> CandidateSet {
        let ready = super::candidate_source::ReadySource(offers);
        let mut sources: Vec<&dyn CandidateSource> = vec![&ready];
        if scope_id.is_none() {
            sources.extend_from_slice(extra);
        }
        self.engine
            .search_scoped(&Query::parse(""), contexts, &sources, scope_id)
    }

    pub fn new(
        registry: &'a ActionRegistry,
        usage: &'a dyn Fn(&str, &str) -> UsageStats,
        facts: &'a SessionFacts,
        now: i64,
        semantic: fn(&str) -> i32,
    ) -> Self {
        Self {
            engine: SearchEngine { usage, facts, now },
            matcher: ActionMatcher::new(registry, usage, facts, now, semantic),
            fallback: TextFallbackSource { registry, facts },
        }
    }

    pub fn search(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        extra: &[&dyn CandidateSource],
    ) -> CandidateSet {
        self.search_scoped(query, contexts, extra, None)
    }

    pub fn search_scoped(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        extra: &[&dyn CandidateSource],
        scope_id: Option<&str>,
    ) -> CandidateSet {
        self.search_scoped_until(query, contexts, extra, scope_id, None)
            .expect("uncancelled search returns results")
    }

    pub fn search_scoped_until(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        extra: &[&dyn CandidateSource],
        scope_id: Option<&str>,
        should_continue: Option<&(dyn Fn() -> bool + Sync)>,
    ) -> Option<CandidateSet> {
        let mut sources: Vec<&dyn CandidateSource> = Vec::with_capacity(extra.len() + 2);
        sources.push(&self.matcher);
        if scope_id.is_none() {
            sources.extend_from_slice(extra);
        }
        sources.push(&self.fallback);
        self.engine
            .search_scoped_until(query, contexts, &sources, scope_id, should_continue)
    }
}

impl SearchEngine<'_> {
    /// Gather, rank and deduplicate. Callers decide which sources run.
    pub fn search(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        sources: &[&dyn CandidateSource],
    ) -> CandidateSet {
        self.search_scoped(query, contexts, sources, None)
    }

    pub fn search_scoped(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        sources: &[&dyn CandidateSource],
        scope_id: Option<&str>,
    ) -> CandidateSet {
        self.search_scoped_until(query, contexts, sources, scope_id, None)
            .expect("uncancelled search returns results")
    }

    pub fn search_scoped_until(
        &self,
        query: &Query,
        contexts: &[ResolvedContext],
        sources: &[&dyn CandidateSource],
        scope_id: Option<&str>,
        should_continue: Option<&(dyn Fn() -> bool + Sync)>,
    ) -> Option<CandidateSet> {
        let search = SearchContext {
            query,
            contexts,
            scope_id,
            ranking: super::candidate_source::SourceRanking {
                usage: self.usage,
                facts: self.facts,
                now: self.now,
            },
            should_continue,
        };
        let is_cancelled = || should_continue.is_some_and(|check| !check());
        if is_cancelled() {
            return None;
        }
        let group_filter = super::scope::group_filter(scope_id, self.facts.frontmost.as_ref());
        let gather = |source: &dyn CandidateSource, existing: &[_]| {
            let mut batch = source.contribute(&search, existing);
            if scope_id.is_some() {
                batch.retain(|candidate| {
                    candidate.presentation.kind == anywhere_protocol::CandidateKind::Action
                        && group_filter.is_none_or(|group| candidate.presentation.group_id == group)
                });
            }
            batch
        };
        let (ranked, fallback): (Vec<_>, Vec<_>) = sources
            .iter()
            .copied()
            .partition(|source| source.stage() == SourceStage::Ranked);

        // Matching. Action matching and other ranked sources are timed apart: folding
        // application matching into `ranking_us` once hid a 1.2s regression behind a
        // metric that was supposed to describe sorting.
        let mut matcher_us = 0;
        let mut sources_us = 0;
        let mut candidates = Vec::new();
        for source in ranked {
            if is_cancelled() {
                return None;
            }
            let started = Instant::now();
            let batch = gather(source, &[]);
            if is_cancelled() {
                return None;
            }
            let elapsed = started.elapsed().as_micros() as u64;
            if source.id() == "actions" {
                matcher_us += elapsed;
            } else {
                sources_us += elapsed;
            }
            if candidates.is_empty() {
                candidates = batch;
            } else {
                candidates.extend(batch);
            }
        }

        if is_cancelled() {
            return None;
        }
        let ranking_started = Instant::now();
        candidates.sort_by(if query.is_empty() {
            compare_empty_query_candidates
        } else {
            compare_candidates
        });
        deduplicate_actions(&mut candidates);
        for source in fallback {
            if is_cancelled() {
                return None;
            }
            let batch = gather(source, &candidates);
            candidates.extend(batch);
        }
        if is_cancelled() {
            return None;
        }

        let ranking_us = ranking_started.elapsed().as_micros() as u64;

        Some(CandidateSet {
            candidates,
            matcher_us,
            sources_us,
            ranking_us,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::action::availability::AvailabilityRule;
    use crate::core::action::bundle::ActionSpec;
    use crate::core::action::descriptor::ActionRegistry;
    use crate::core::action::handler::{ActionHandler, ExecutionOutput};
    use crate::core::context::{ContextValue, ResolvedContext};
    use crate::core::ranking::score::{UsageStats, FALLBACK_CEILING};
    use crate::core::search::candidate::action_candidate_id;
    use crate::core::session::facts::{FactValue, SessionFacts, CLIPBOARD, GIT};
    use crate::features::applications::index::IndexedApplication;
    use crate::features::applications::source::application_candidate_id;
    use crate::features::applications::source::ApplicationSource;
    use crate::features::recognized_contexts;
    use anywhere_platform::ApplicationInfo;
    use anywhere_protocol::*;

    fn contexts(input: &str) -> Vec<ResolvedContext> {
        recognized_contexts(input)
    }

    fn facts() -> SessionFacts {
        SessionFacts::default().with(GIT, FactValue::Flag(true))
    }

    fn no_usage(_: &str, _: &str) -> UsageStats {
        UsageStats::default()
    }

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

    fn text_action(
        id: &'static str,
        title: &'static str,
        availability: AvailabilityRule,
    ) -> ActionSpec {
        ActionSpec {
            localized_titles: &[],
            id,
            title,
            accepts: TEXT,
            handler: &Noop,
            availability,
            base_priority: 0,
            icon: "copy",
            aliases: &[],
            keywords: &[],
            primary_action: false,
        }
    }

    #[test]
    fn rows_share_only_their_own_context_and_keep_clipboard_text_private() {
        let mut registry = ActionRegistry::default();
        for id in ["test.first", "test.second"] {
            registry
                .register(text_action(id, id, AvailabilityRule::Enabled).descriptor("test"))
                .unwrap();
        }
        let contexts = ["secret", "private"].map(|text| {
            ResolvedContext::new(
                TEXT,
                ContextValue::Text(text.into()),
                ContextSource::Clipboard,
                "fixture",
            )
        });
        let rows = ActionMatcher::new(&registry, &no_usage, &facts(), 0, |_| 0)
            .match_actions(&Query::default(), &contexts);
        assert_eq!(rows.len(), 4);
        for (pair, context) in rows.as_chunks::<2>().0.iter().zip(&contexts) {
            assert!(std::ptr::eq(
                pair[0].context().unwrap(),
                pair[1].context().unwrap()
            ));
            for row in pair {
                assert_eq!(row.context(), Some(context));
                let presentation = &row.presentation;
                assert_eq!(
                    presentation.id,
                    action_candidate_id(presentation.command_id.as_deref().unwrap(), context)
                );
                assert_eq!(presentation.subtitle, Some(context.display_detail()));
                assert_eq!(presentation.execution_target_label, presentation.subtitle);
            }
        }
    }

    #[test]
    fn dedup_keeps_rank_and_unions_roots_without_merging_different_targets() {
        let mut registry = ActionRegistry::default();
        registry
            .register(text_action("test.run", "Run", AvailabilityRule::Enabled).descriptor("test"))
            .unwrap();
        let contexts = ["a", "b", "a", "a"].map(|text| {
            ResolvedContext::new(
                TEXT,
                ContextValue::Text(text.into()),
                ContextSource::UserInput,
                "fixture",
            )
        });
        let mut rows = ActionMatcher::new(&registry, &no_usage, &facts(), 0, |_| 0)
            .match_actions(&Query::default(), &contexts);
        rows[0].presentation.title = "first".into();
        rows[2].presentation.owning_app = Some("app".into());
        rows[2].presentation.context_keys = vec!["extra".into()];
        rows[3].presentation.context_keys = vec!["extra".into(), "last".into()];
        let first_key = rows[0].presentation.context_keys[0].clone();
        let mut workspace = rows[0].clone();
        if let super::super::candidate::CandidateTarget::Action { context, .. } =
            &mut workspace.target
        {
            std::sync::Arc::make_mut(context).type_id = LAUNCHER_ENTRY_CONTEXT.into();
        }
        rows.insert(0, workspace);
        deduplicate_actions(&mut rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].presentation.title, "first");
        assert_eq!(rows[0].presentation.owning_app.as_deref(), Some("app"));
        assert_eq!(
            rows[0].presentation.context_keys,
            [first_key, "extra".into(), "last".into()]
        );
        assert_eq!(rows[1].context(), Some(&contexts[1]));
    }

    fn registry_with_text_actions(actions: Vec<ActionSpec>) -> ActionRegistry {
        let mut registry = crate::application::builtin_registry();
        for spec in actions {
            registry.register(spec.descriptor("test")).unwrap();
        }
        registry
            .register(
                ActionSpec {
                    localized_titles: &[],
                    id: "example.search",
                    title: "Search Example",
                    accepts: anywhere_protocol::TEXT,
                    handler: &Noop,
                    availability: AvailabilityRule::Enabled,
                    base_priority: 40,
                    icon: "globe",
                    aliases: &["example"],
                    keywords: &["web"],
                    primary_action: false,
                }
                .descriptor("web"),
            )
            .unwrap();
        registry
    }

    fn availability_of<'a>(
        set: &'a CandidateSet,
        command: &str,
    ) -> Option<&'a anywhere_protocol::Availability> {
        set.candidates
            .iter()
            .find(|candidate| candidate.presentation.command_id.as_deref() == Some(command))
            .map(|candidate| &candidate.presentation.availability)
    }

    fn builtin_engine<'a>(
        registry: &'a ActionRegistry,
        usage: &'a dyn Fn(&str, &str) -> UsageStats,
        facts: &'a SessionFacts,
    ) -> ActionSearch<'a> {
        ActionSearch::new(
            registry,
            usage,
            facts,
            1000,
            crate::features::context_semantic,
        )
    }

    /// The application index as a candidate source, for the tests that search it.
    fn application_sources<'a>(
        applications: &'a [IndexedApplication],
        usage: &'a dyn Fn(&str, &str) -> UsageStats,
    ) -> Vec<&'a dyn crate::core::search::candidate_source::CandidateSource> {
        // Leaked deliberately: a test-local source only has to outlive the call.
        vec![Box::leak(Box::new(ApplicationSource {
            applications,
            app_usage: usage,
            now: 1000,
        }))]
    }

    #[test]
    fn empty_lists_use_exact_frequency_then_recency_and_scopes_keep_the_same_order() {
        let registry = crate::application::builtin_registry();
        let contexts = vec![
            ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory("/tmp/project".into()),
                ContextSource::ApplicationContext,
                "directory",
            ),
            ResolvedContext::new(
                GIT_REPOSITORY,
                ContextValue::Repository("/tmp/project".into()),
                ContextSource::ApplicationContext,
                "git",
            ),
        ];
        let usage = |action: &str, _: &str| match action {
            // All exceed the old 20-use cap and f32's exact integer range.
            "core.git.copy_branch_name" => UsageStats {
                execute_count: u32::MAX,
                last_executed_at: 1,
            },
            "core.git.status" => UsageStats {
                execute_count: u32::MAX - 1,
                last_executed_at: 500,
            },
            "core.git.log" => UsageStats {
                execute_count: u32::MAX - 1,
                last_executed_at: 900,
            },
            _ => UsageStats::default(),
        };
        let mut facts = facts();
        facts.frontmost = Some(ApplicationInfo {
            bundle_id: "test.editor".into(),
            name: "Editor".into(),
            pid: 1,
            instance_id: Some("instance".into()),
        });
        let engine = builtin_engine(&registry, &usage, &facts);
        let all = engine.search_scoped(&Query::parse(""), &contexts, &[], Some("app.test.editor"));
        let ids: Vec<_> = all
            .candidates
            .iter()
            .map(|row| row.presentation.command_id.as_deref().unwrap())
            .collect();
        assert_eq!(
            &ids[..3],
            [
                "core.git.copy_branch_name",
                "core.git.log",
                "core.git.status"
            ]
        );
        let git = engine.search_scoped(&Query::parse(""), &contexts, &[], Some("git"));
        let git_ids: Vec<_> = git
            .candidates
            .iter()
            .map(|row| row.presentation.id.clone())
            .collect();
        let from_all: Vec<_> = all
            .candidates
            .iter()
            .filter(|row| row.presentation.group_id == "git")
            .map(|row| row.presentation.id.clone())
            .collect();
        assert_eq!(git_ids, from_all);
        let queried = engine.search(&Query::parse("Git Status"), &contexts, &[]);
        assert_eq!(
            queried.candidates[0].presentation.command_id.as_deref(),
            Some("core.git.status")
        );
        // No usage still yields the stable context/default-priority cold start.
        let unused =
            builtin_engine(&registry, &no_usage, &facts).search(&Query::parse(""), &contexts, &[]);
        assert_eq!(
            unused.candidates[0].presentation.command_id.as_deref(),
            Some("core.git.status")
        );
    }

    #[test]
    fn directory_context_orders_the_documented_examples() {
        let registry = crate::application::builtin_registry();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        std::fs::create_dir(path.join(".git")).unwrap();
        let mut contexts = vec![ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory(path.clone()),
            ContextSource::ApplicationContext,
            "finder",
        )];
        contexts.push(ResolvedContext::new(
            GIT_REPOSITORY,
            ContextValue::Repository(path),
            ContextSource::ApplicationContext,
            "git",
        ));
        let usage = no_usage;
        let facts = SessionFacts::default().with(GIT, FactValue::Flag(true));
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        let titles = set
            .candidates
            .iter()
            .map(|c| c.presentation.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            &titles[..3],
            ["Git Status", "Open Terminal Here", "Git Log"],
            "git directory example"
        );

        contexts.retain(|context| context.type_id != GIT_REPOSITORY);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        let titles = set
            .candidates
            .iter()
            .map(|c| c.presentation.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            &titles[..3],
            ["Open Terminal Here", "Copy Path", "Open Directory"]
        );
    }

    /// Home is a view limit, not a reason to drop candidates.
    ///
    /// Truncating the set left scope id lists referring to entries that no longer
    /// existed, so a populated group could render empty.
    #[test]
    fn every_scope_id_resolves_to_a_candidate() {
        let registry = crate::application::builtin_registry();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        let mut contexts = vec![
            ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory(path.clone()),
                ContextSource::ApplicationContext,
                "finder",
            ),
            ResolvedContext::new(
                GIT_REPOSITORY,
                ContextValue::Repository(path),
                ContextSource::ApplicationContext,
                "git",
            ),
        ];
        // Several distinct directories, so the set comfortably exceeds the Home limit.
        let extra = tempfile::tempdir().unwrap();
        for index in 0..4 {
            let nested = extra.path().join(format!("d{index}"));
            std::fs::create_dir_all(&nested).unwrap();
            contexts.push(ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory(nested.canonicalize().unwrap()),
                ContextSource::ApplicationContext,
                "finder",
            ));
        }
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        assert!(
            set.candidates.len() > 7,
            "this fixture must exceed the Home limit to be meaningful: {} candidates",
            set.candidates.len()
        );
        for candidate in &set.candidates {
            assert!(candidate
                .presentation
                .context_keys
                .iter()
                .all(|key| contexts
                    .iter()
                    .any(|context| crate::core::context::navigation::root_key(
                        context, &contexts
                    ) == *key)));
        }
    }

    #[test]
    fn home_is_bounded_while_search_stays_scrollable() {
        let registry = crate::application::builtin_registry();
        let mut contexts = contexts(&"a".repeat(60));
        contexts.push(ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory("/tmp".into()),
            ContextSource::ApplicationContext,
            "finder",
        ));
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        // Home keeps every candidate; the host limits what it displays.
        let home = engine.search(&Query::parse(""), &contexts, &[]);
        assert!(!home.candidates.is_empty());
        let search = engine.search(&Query::parse("copy"), &contexts, &[]);
        // Search results stay scrollable; only Home is capped at seven rows.
        assert!(!search.candidates.is_empty(), "{:?}", search.candidates);
        assert!(search.candidates.iter().all(|c| c
            .presentation
            .title
            .to_lowercase()
            .contains("copy")
            || c.presentation.title == "Web Search"));
    }

    #[test]
    fn usage_orders_actions_without_creating_group_scopes() {
        let registry = crate::application::builtin_registry();
        let mut directory = ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory("/tmp/project".into()),
            ContextSource::ApplicationContext,
            "finder",
        );
        directory.id = "c0".into();
        let mut git = ResolvedContext::new(
            GIT_REPOSITORY,
            ContextValue::Repository("/tmp/project".into()),
            ContextSource::ApplicationContext,
            "git",
        );
        git.id = "c1".into();
        git.source_context_id = Some(directory.id.clone());
        let root = crate::core::context::navigation::key(&directory);
        let contexts = vec![directory, git];
        let usage = |_: &str, kind: &str| {
            if kind == DIRECTORY {
                UsageStats {
                    execute_count: 80,
                    last_executed_at: 1000,
                }
            } else {
                UsageStats::default()
            }
        };
        let facts = facts();
        let set =
            builtin_engine(&registry, &usage, &facts).search(&Query::parse(""), &contexts, &[]);
        assert_eq!(set.candidates[0].context().unwrap().type_id, DIRECTORY);
        assert!(set
            .candidates
            .iter()
            .all(|offer| offer.presentation.context_keys == [root.clone()]));
        let summary = crate::application::context_projection::build(&contexts, &set.candidates);
        let roots: Vec<_> = summary
            .iter()
            .filter(|context| !context.candidate_ids.is_empty())
            .collect();
        assert_eq!(roots.len(), 1);
        assert!(set
            .candidates
            .iter()
            .any(|offer| offer.presentation.group_id == "git"));
        assert!(set
            .candidates
            .iter()
            .any(|offer| offer.presentation.group_id == "folder"));
    }

    #[test]
    fn copy_path_is_hidden_when_the_clipboard_already_holds_it() {
        let registry = crate::application::builtin_registry();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        let contexts = vec![ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory(path.clone()),
            ContextSource::ApplicationContext,
            "finder",
        )];
        let usage = no_usage;
        let mut session = facts();
        let engine = builtin_engine(&registry, &usage, &session);
        assert!(engine
            .search(&Query::parse(""), &contexts, &[])
            .candidates
            .iter()
            .any(|c| c.presentation.title == "Copy Path"));

        session
            .insert(
                CLIPBOARD,
                FactValue::Text(path.to_string_lossy().into_owned()),
            )
            .unwrap();
        let engine = builtin_engine(&registry, &usage, &session);
        assert!(!engine
            .search(&Query::parse(""), &contexts, &[])
            .candidates
            .iter()
            .any(|c| c.presentation.title == "Copy Path"));
    }

    #[test]
    fn git_actions_are_disabled_rather_than_hidden_without_git() {
        let registry = crate::application::builtin_registry();
        let contexts = vec![ResolvedContext::new(
            GIT_REPOSITORY,
            ContextValue::Repository("/tmp".into()),
            ContextSource::ApplicationContext,
            "git",
        )];
        let usage = no_usage;
        let facts = SessionFacts::default();
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        let status = set
            .candidates
            .iter()
            .find(|c| c.presentation.title == "Git Status")
            .expect("git status stays visible so the group is discoverable");
        assert_eq!(
            status.presentation.availability.state,
            AvailabilityState::Disabled
        );
        assert_eq!(
            status.presentation.availability.reason.as_deref(),
            Some("无法确认 Git 是否可用")
        );

        let facts = SessionFacts::default().with(GIT, FactValue::Flag(false));
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        let status = set
            .candidates
            .iter()
            .find(|c| c.presentation.title == "Git Status")
            .unwrap();
        assert_eq!(
            status.presentation.availability.reason.as_deref(),
            Some("Git 不可用")
        );
    }

    #[test]
    fn application_search_matches_names_aliases_and_keywords() {
        let registry = crate::application::builtin_registry();
        let applications = vec![IndexedApplication {
            bundle_id: "com.google.Chrome".into(),
            name: "Google Chrome".into(),
            path: "/Applications/Google Chrome.app".into(),
            aliases: vec!["chrome".into()],
            keywords: vec!["browser".into()],
            ..Default::default()
        }
        .prepared()];
        let chrome_contexts = contexts("chrome");
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        let sources = application_sources(&applications, &usage);
        let set = engine.search(&Query::parse("chrome"), &chrome_contexts, &sources);
        assert_eq!(set.candidates[0].presentation.title, "Google Chrome");
        assert_eq!(
            set.candidates[0].presentation.kind,
            CandidateKind::Application
        );
        let by_keyword = engine.search(
            &Query::parse("browser"),
            &self::contexts("browser"),
            &sources,
        );
        assert_eq!(by_keyword.candidates[0].presentation.title, "Google Chrome");
        // Applications never appear in Context Home.
        let home = engine.search(&Query::parse(""), &chrome_contexts, &sources);
        assert!(home
            .candidates
            .iter()
            .all(|c| c.presentation.kind != CandidateKind::Application));
    }

    #[test]
    fn action_search_finds_git_status_by_partial_words() {
        let registry = crate::application::builtin_registry();
        let contexts = vec![
            ResolvedContext::new(
                DIRECTORY,
                ContextValue::Directory("/tmp".into()),
                ContextSource::ApplicationContext,
                "finder",
            ),
            ResolvedContext::new(
                GIT_REPOSITORY,
                ContextValue::Repository("/tmp".into()),
                ContextSource::ApplicationContext,
                "git",
            ),
        ];
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse("git sta"), &contexts, &[]);
        assert_eq!(set.candidates[0].presentation.title, "Git Status");
    }

    #[test]
    fn typed_object_actions_survive_a_query_without_a_title_match() {
        let registry = crate::application::builtin_registry();
        let url_contexts = contexts("https://github.com");
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse("https://github.com"), &url_contexts, &[]);
        let titles = set
            .candidates
            .iter()
            .map(|c| c.presentation.title.as_str())
            .collect::<Vec<_>>();
        assert!(titles.contains(&"Open in Default Browser"), "{titles:?}");
        assert!(titles.contains(&"Copy URL"), "{titles:?}");
        // No text fallback ships with the host: a built-in web search could only
        // hardcode one provider, so it is a plugin decision instead.
        assert!(
            !titles.iter().any(|title| title.contains("Web Search")),
            "the host must not ship a hardcoded web search: {titles:?}"
        );

        // An unrelated sentence must not surface URL actions for a URL context.
        let unrelated = contexts("hello world");
        let set = engine.search(&Query::parse("hello"), &unrelated, &[]);
        assert!(set
            .candidates
            .iter()
            .all(|c| c.presentation.title != "Open in Default Browser"));
    }

    #[test]
    fn candidate_ids_are_stable_business_identity() {
        let context = ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory("/tmp".into()),
            ContextSource::ApplicationContext,
            "finder",
        );
        let id = action_candidate_id("core.directory.copy", &context);
        assert!(id.starts_with("action:core.directory.copy:core.directory:"));
        assert!(!id.contains("/tmp"));
        assert_eq!(id, action_candidate_id("core.directory.copy", &context));
        assert_eq!(
            application_candidate_id("com.google.Chrome", "/Applications/Chrome.app"),
            "app:com.google.Chrome:/Applications/Chrome.app"
        );
    }

    #[test]
    fn application_directory_keeps_its_own_context_identity() {
        let registry = crate::application::builtin_registry();
        let contexts = vec![ResolvedContext::new(
            DIRECTORY,
            ContextValue::Directory("/tmp".into()),
            ContextSource::ApplicationContext,
            "finder",
        )];
        let usage = no_usage;
        let mut facts = facts();
        facts.frontmost = Some(ApplicationInfo {
            bundle_id: "com.apple.finder".into(),
            name: "Finder".into(),
            pid: 1,
            instance_id: None,
        });
        let engine = builtin_engine(&registry, &usage, &facts);
        let set = engine.search(&Query::parse(""), &contexts, &[]);
        let root = crate::core::context::navigation::key(&contexts[0]);
        assert!(!set.candidates.is_empty());
        assert!(set
            .candidates
            .iter()
            .all(|candidate| candidate.presentation.context_keys == [root.clone()]));
        assert!(set
            .candidates
            .iter()
            .all(|candidate| candidate.presentation.kind == CandidateKind::Action));
    }

    #[test]
    fn text_action_availability_matches_on_name_hit_and_fallback() {
        let registry = registry_with_text_actions(vec![
            text_action(
                "test.text.hide",
                "Hidden Echo",
                AvailabilityRule::hide_if(CLIPBOARD),
            ),
            text_action(
                "test.text.require",
                "Need Git Text",
                AvailabilityRule::require(GIT, "git is not installed"),
            ),
        ]);
        let usage = no_usage;
        let query_hit = "hidden echo";
        let query_miss = "zzzznotaname";

        let enabled = SessionFacts::default()
            .with(GIT, FactValue::Flag(true))
            .with(CLIPBOARD, FactValue::Text("unrelated".into()));
        let engine = builtin_engine(&registry, &usage, &enabled);
        for query in [query_hit, query_miss] {
            let set = engine.search(&Query::parse(query), &contexts(query), &[]);
            let hide = availability_of(&set, "test.text.hide").expect(query);
            let require = availability_of(&set, "test.text.require").expect(query);
            assert_eq!(hide.state, AvailabilityState::Enabled, "{query}");
            assert_eq!(require.state, AvailabilityState::Enabled, "{query}");
        }

        let hidden = SessionFacts::default()
            .with(GIT, FactValue::Flag(true))
            .with(CLIPBOARD, FactValue::Text(query_hit.into()));
        let engine = builtin_engine(&registry, &usage, &hidden);
        let matched = engine.search(&Query::parse(query_hit), &contexts(query_hit), &[]);
        assert!(availability_of(&matched, "test.text.hide").is_none());
        let fallback_hidden = SessionFacts::default()
            .with(GIT, FactValue::Flag(true))
            .with(CLIPBOARD, FactValue::Text(query_miss.into()));
        let engine = builtin_engine(&registry, &usage, &fallback_hidden);
        let fallback = engine.search(&Query::parse(query_miss), &contexts(query_miss), &[]);
        assert!(availability_of(&fallback, "test.text.hide").is_none());

        let disabled = SessionFacts::default().with(GIT, FactValue::Flag(false));
        let engine = builtin_engine(&registry, &usage, &disabled);
        for query in ["need git text", query_miss] {
            let set = engine.search(&Query::parse(query), &contexts(query), &[]);
            let require = availability_of(&set, "test.text.require").expect(query);
            assert_eq!(require.state, AvailabilityState::Disabled, "{query}");
            assert_eq!(require.reason.as_deref(), Some("git is not installed"));
        }
    }

    #[test]
    fn text_fallback_omits_already_ranked_actions_across_the_index_threshold() {
        for count in [16, 17, 100] {
            let mut registry = ActionRegistry::default();
            for index in 0..count {
                let mut action =
                    text_action("hit", "Hit", AvailabilityRule::Enabled).descriptor("test");
                action.id = format!("hit.{index}");
                registry.register(action).unwrap();
            }
            registry
                .register(
                    text_action("other", "Other", AvailabilityRule::Enabled).descriptor("test"),
                )
                .unwrap();
            let context = ResolvedContext::new(
                TEXT,
                ContextValue::Text("payload".into()),
                ContextSource::Clipboard,
                "fixture",
            );
            let set = ActionSearch::new(&registry, &no_usage, &facts(), 0, |_| 0).search(
                &Query::parse("hit"),
                &[context],
                &[],
            );
            assert_eq!(set.candidates.len(), count + 1);
            let last = set.candidates.last().unwrap();
            assert_eq!(last.presentation.command_id.as_deref(), Some("other"));
            assert_eq!(last.context().unwrap().source, ContextSource::UserInput);
        }
    }

    #[test]
    fn enabled_text_fallback_follows_ranked_matches_without_duplicates() {
        let registry = registry_with_text_actions(Vec::new());
        let usage = no_usage;
        let facts = facts();
        let engine = builtin_engine(&registry, &usage, &facts);
        let url = "https://github.com";
        let set = engine.search(&Query::parse(url), &contexts(url), &[]);
        let ids = set
            .candidates
            .iter()
            .filter_map(|candidate| candidate.presentation.command_id.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(
            ids.iter().filter(|id| **id == "example.search").count(),
            1,
            "{ids:?}"
        );
        let fallback_at = ids.iter().position(|id| *id == "example.search").unwrap();
        assert!(
            fallback_at > 0,
            "fallback must follow ranked matches: {ids:?}"
        );
        assert!(
            set.candidates[fallback_at].presentation.score <= FALLBACK_CEILING,
            "{}",
            set.candidates[fallback_at].presentation.score
        );

        let set = engine.search(&Query::parse("search"), &contexts("search"), &[]);
        let matches = set
            .candidates
            .iter()
            .filter(|candidate| {
                candidate.presentation.command_id.as_deref() == Some("example.search")
            })
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1);
        assert!(matches[0].presentation.score > FALLBACK_CEILING);
    }
}
