//! Built-in Browser Workbench feature for Chrome and Edge Tabs, Bookmarks, and History.
pub mod model;
pub mod service;

use self::{
    model::{BrowserMode, BrowserWorkbenchInput},
    service::BrowserWorkbenchService,
};
use crate::{
    core::{
        action::{
            availability::{self, AvailabilityRule},
            descriptor::{ActionDefinition, ActionExecutor},
            group::groups,
            handler::{ActionHandler, ActionHandlerRef, ExecutionOutput},
        },
        context::ResolvedContext,
        session::facts::SessionFacts,
    },
    features::{
        contribution::FeatureContribution, descriptor::FeatureDescriptor,
        services::FeatureServices, BuiltinFeature, FeatureBindings,
    },
};
use anyhow::ensure;
use anywhere_platform::BrowserKind;
use anywhere_protocol::{
    extension::ExtensionCapability as Capability, ContextMatcher, HostView, APPLICATION,
};
use std::sync::Arc;

pub const WORKBENCH_PAGE_ID: &str = "browser.workbench";

pub struct Feature;

const DESCRIPTOR: FeatureDescriptor = FeatureDescriptor::new(
    "browser",
    "Browser Workbench",
    &[
        Capability::RenderUi,
        Capability::OpenUrl,
        Capability::ClipboardWrite,
    ],
);

struct OpenBrowserWorkbench {
    service: Arc<BrowserWorkbenchService>,
    browser: BrowserKind,
    mode: BrowserMode,
    availability: AvailabilityRule,
}

impl ActionHandler for OpenBrowserWorkbench {
    fn execute(
        &self,
        context: &ResolvedContext,
        _: &dyn anywhere_platform::Platform,
    ) -> anyhow::Result<ExecutionOutput> {
        ensure!(
            availability::evaluate(&self.availability, context, &SessionFacts::default())
                .is_executable(),
            "browser action does not match this application"
        );
        ensure!(
            self.service.is_browser_enabled(self.browser),
            "{} workbench is disabled",
            self.browser.display_name()
        );
        let input = BrowserWorkbenchInput {
            browser: self.browser,
            mode: self.mode,
        };
        Ok(ExecutionOutput::view(HostView::NativeTool {
            id: WORKBENCH_PAGE_ID.into(),
            input: serde_json::to_string(&input)?,
        }))
    }
}

impl BuiltinFeature for Feature {
    fn descriptor(&self) -> &'static FeatureDescriptor {
        &DESCRIPTOR
    }

    fn contribution(&self) -> FeatureContribution {
        FeatureContribution::new(DESCRIPTOR.id, vec![], vec![])
    }

    fn bind_services(&self, services: &mut FeatureServices) -> anyhow::Result<FeatureBindings> {
        let service = services.browser()?;
        let mut actions = Vec::new();
        for browser in BrowserKind::ALL {
            let bundle_ids: Vec<String> = browser
                .bundle_ids()
                .iter()
                .map(|id| (*id).to_owned())
                .collect();
            let availability = AvailabilityRule::ForApplications {
                bundle_ids: bundle_ids.clone(),
                entry_context: Some(crate::features::tools::ENTRY_CONTEXT.into()),
            };
            for mode in BrowserMode::ALL {
                let (title, zh_title, icon, aliases) = action_metadata(browser, mode);
                actions.push(ActionDefinition {
                    id: format!("core.browser.{}.{}", browser.id(), mode.id()),
                    title: title.into(),
                    localized_titles: std::collections::BTreeMap::from([(
                        "zh".into(),
                        zh_title.into(),
                    )]),
                    subtitle: None,
                    shortcut: None,
                    accepts: [APPLICATION, crate::features::tools::ENTRY_CONTEXT]
                        .into_iter()
                        .map(|type_id| ContextMatcher {
                            type_id: type_id.into(),
                        })
                        .collect(),
                    executor: ActionExecutor::Native(ActionHandlerRef::owned(
                        OpenBrowserWorkbench {
                            service: service.clone(),
                            browser,
                            mode,
                            availability: availability.clone(),
                        },
                    )),
                    availability: availability.clone(),
                    base_priority: 46,
                    icon: icon.into(),
                    group_id: groups::APP.into(),
                    aliases: aliases.into_iter().map(str::to_owned).collect(),
                    keywords: vec![],
                    owning_app: browser.bundle_ids().first().map(|id| (*id).to_owned()),
                    menu_path: vec![],
                    primary_action: false,
                    search_title: None,
                });
            }
        }
        Ok(FeatureBindings {
            actions,
            ..Default::default()
        })
    }
}

fn action_metadata(
    browser: BrowserKind,
    mode: BrowserMode,
) -> (&'static str, &'static str, &'static str, Vec<&'static str>) {
    match (browser, mode) {
        (BrowserKind::Chrome, BrowserMode::Tabs) => (
            "Chrome Tabs",
            "Chrome 标签页",
            "tabs",
            vec![
                "chrome tabs",
                "switch chrome tab",
                "close chrome tab",
                "谷歌浏览器标签页",
                "浏览器标签页",
                "标签页",
            ],
        ),
        (BrowserKind::Chrome, BrowserMode::Bookmarks) => (
            "Chrome Bookmarks",
            "Chrome 书签",
            "bookmarks",
            vec!["chrome bookmarks", "谷歌浏览器书签", "浏览器书签", "书签"],
        ),
        (BrowserKind::Chrome, BrowserMode::History) => (
            "Chrome History",
            "Chrome 历史记录",
            "history",
            vec!["chrome history", "谷歌浏览器历史", "浏览器历史", "浏览历史"],
        ),
        (BrowserKind::Edge, BrowserMode::Tabs) => (
            "Edge Tabs",
            "Edge 标签页",
            "tabs",
            vec![
                "edge tabs",
                "switch edge tab",
                "Edge 标签页",
                "浏览器标签页",
                "标签页",
            ],
        ),
        (BrowserKind::Edge, BrowserMode::Bookmarks) => (
            "Edge Bookmarks",
            "Edge 书签",
            "bookmarks",
            vec!["edge bookmarks", "Edge 书签", "浏览器书签", "书签"],
        ),
        (BrowserKind::Edge, BrowserMode::History) => (
            "Edge History",
            "Edge 历史记录",
            "history",
            vec!["edge history", "Edge 历史记录", "浏览器历史", "浏览历史"],
        ),
    }
}
