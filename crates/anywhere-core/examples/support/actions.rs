use anyhow::Result;
use anywhere_core::core::{
    action::{
        availability::AvailabilityRule,
        descriptor::{ActionDefinition, ActionExecutor, ActionRegistry},
        handler::{ActionHandler, ActionHandlerRef, ExecutionOutput},
    },
    context::{ContextValue, ResolvedContext},
};
use anywhere_protocol::{ContextMatcher, ContextSource, APPLICATION};

struct BenchHandler;
impl ActionHandler for BenchHandler {
    fn execute(
        &self,
        _: &ResolvedContext,
        _: &dyn anywhere_platform::Platform,
    ) -> Result<ExecutionOutput> {
        Ok(ExecutionOutput::dismiss())
    }
}

pub fn menu() -> Result<(ActionRegistry, [ResolvedContext; 1])> {
    let mut registry = ActionRegistry::default();
    for index in 0..1000 {
        registry.register(ActionDefinition {
            id: format!("bench.menu.{index}"),
            title: format!("Operation {index}"),
            localized_titles: Default::default(),
            subtitle: None,
            shortcut: None,
            accepts: vec![
                ContextMatcher {
                    type_id: APPLICATION.into(),
                },
                ContextMatcher {
                    type_id: anywhere_protocol::TEXT.into(),
                },
            ],
            executor: ActionExecutor::Native(ActionHandlerRef::Static(&BenchHandler)),
            availability: AvailabilityRule::Enabled,
            base_priority: 0,
            icon: "menu".into(),
            group_id: "bench".into(),
            aliases: vec![],
            keywords: vec![],
            owning_app: Some("dev.example.editor".into()),
            menu_path: vec![],
            primary_action: true,
            search_title: None,
        })?;
    }
    let contexts = [ResolvedContext::new(
        APPLICATION,
        ContextValue::Application {
            bundle_id: "dev.example.editor".into(),
            name: "Example Editor".into(),
        },
        ContextSource::ForegroundApplication,
        "synthetic",
    )];
    Ok((registry, contexts))
}
