//! Built-in instant calculator and converter feature (math, bitwise, radix, units, timestamps, colors, UUID).
pub mod engine;
mod units;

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
            query::Query,
        },
    },
    features::{
        contribution::FeatureContribution, descriptor::FeatureDescriptor,
        services::FeatureServices, BuiltinFeature, FeatureBindings,
    },
};
use anyhow::Result;
use anywhere_platform::Platform;
use anywhere_protocol::{extension::ExtensionCapability as Capability, TEXT};
use std::sync::Arc;

pub const COPY_RESULT: &str = "core.calculator.copy";
const CALC_RESULT_CONTEXT: &str = "core.calculator.result";
const INSTANT_RESULT_SCORE: f32 = 2_000_000.0;

pub struct Feature;

pub const DESCRIPTOR: FeatureDescriptor = FeatureDescriptor::new(
    "calculator",
    "Calculator & Converter",
    &[Capability::ClipboardWrite],
);

pub fn descriptor() -> &'static FeatureDescriptor {
    &DESCRIPTOR
}

struct CopyResultAction;

impl ActionHandler for CopyResultAction {
    fn binding_policy(&self) -> crate::core::action::identity::BindingPolicy {
        crate::core::action::identity::BindingPolicy::Unavailable {
            reason: "Type an expression in global search to copy its result.",
        }
    }

    fn execute(
        &self,
        context: &ResolvedContext,
        platform: &dyn Platform,
    ) -> Result<ExecutionOutput> {
        let value = context.value.shared_text();
        anyhow::ensure!(!value.is_empty(), "calculator result required");
        crate::features::host_services::for_feature(descriptor(), platform)?.copy_text(&value)?;
        Ok(ExecutionOutput::dismiss())
    }
}

fn copy_action_definition() -> ActionDefinition {
    ActionDefinition {
        localized_titles: [("zh".into(), "复制计算结果".into())].into(),
        id: COPY_RESULT.into(),
        title: "Copy Result".into(),
        subtitle: None,
        shortcut: None,
        accepts: vec![anywhere_protocol::ContextMatcher {
            type_id: CALC_RESULT_CONTEXT.into(),
        }],
        executor: ActionExecutor::Native(ActionHandlerRef::owned(CopyResultAction)),
        availability: AvailabilityRule::Enabled,
        base_priority: 50,
        icon: "calculator".into(),
        group_id: "tools".into(),
        aliases: vec!["calc".into(), "calculator".into(), "计算器".into()],
        keywords: vec!["math".into(), "convert".into(), "换算".into()],
        owning_app: None,
        menu_path: vec![],
        primary_action: true,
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

    fn bind_services(&self, _services: &mut FeatureServices) -> Result<FeatureBindings> {
        let action = copy_action_definition();
        let mut registry = ActionRegistry::default();
        registry.register_owned(action.clone(), Some(descriptor().id))?;
        Ok(FeatureBindings {
            actions: vec![action],
            sources: crate::core::search::candidate_source::SourceSet {
                synchronous: vec![Arc::new(CalculatorSource { registry })],
                ..Default::default()
            },
        })
    }
}

struct CalculatorSource {
    registry: ActionRegistry,
}

impl CandidateSource for CalculatorSource {
    fn id(&self) -> &'static str {
        "calculator"
    }

    fn candidates(&self, search: &SearchContext<'_>) -> Vec<Candidate> {
        if search.scope_id.is_some() {
            return vec![];
        }
        let (result, source) = if !search.query.is_empty() {
            let Some(result) = engine::evaluate(&search.query.raw_input) else {
                return vec![];
            };
            (result, ContextSource::UserInput)
        } else {
            let Some(selected) = search
                .contexts
                .iter()
                .find(|ctx| ctx.type_id == TEXT && ctx.source == ContextSource::SelectedText)
            else {
                return vec![];
            };
            let Some(result) = engine::evaluate_selection(&selected.value.shared_text()) else {
                return vec![];
            };
            (result, ContextSource::SelectedText)
        };
        let ranking = search.ranking;
        let matcher = ActionMatcher::new(
            &self.registry,
            ranking.usage,
            ranking.facts,
            ranking.now,
            |_| 0,
        );
        let context = ResolvedContext::new(
            CALC_RESULT_CONTEXT,
            ContextValue::Text(result.copy_value.into()),
            source,
            "calculator",
        );
        let mut candidates = matcher.match_actions(&Query::parse(""), &[context]);
        for candidate in &mut candidates {
            candidate.presentation.title = result.display.clone();
            candidate.presentation.subtitle = Some(result.summary.clone());
            candidate.presentation.score = INSTANT_RESULT_SCORE;
            candidate.presentation.primary_action = true;
            candidate.presentation.section_label = Some("Calculator".into());
        }
        candidates
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::search::candidate_source::SourceRanking;

    #[test]
    fn source_emits_top_candidate_for_expressions_and_selected_text() {
        let mut services = FeatureServices::new(Err("test-no-storage".into()));
        let bindings = Feature.bind_services(&mut services).unwrap();
        let source = &bindings.sources.synchronous[0];

        let query = Query::parse("1280 * 0.85");
        let results = source.candidates(&SearchContext {
            query: &query,
            contexts: &[],
            scope_id: None,
            ranking: SourceRanking::default(),
            should_continue: None,
        });
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].presentation.title, "1088");
        assert_eq!(
            results[0].presentation.command_id.as_deref(),
            Some(COPY_RESULT)
        );

        let empty = Query::parse("");
        let selected = ResolvedContext::new(
            TEXT,
            ContextValue::Text("2斤 转 kg".into()),
            ContextSource::SelectedText,
            "test",
        );
        let from_selection = source.candidates(&SearchContext {
            query: &empty,
            contexts: &[selected],
            scope_id: None,
            ranking: SourceRanking::default(),
            should_continue: None,
        });
        assert_eq!(from_selection.len(), 1);
        assert_eq!(from_selection[0].presentation.title, "1 kg");

        let word = Query::parse("firefox");
        assert!(source
            .candidates(&SearchContext {
                query: &word,
                contexts: &[],
                scope_id: None,
                ranking: SourceRanking::default(),
                should_continue: None,
            })
            .is_empty());
    }
}
