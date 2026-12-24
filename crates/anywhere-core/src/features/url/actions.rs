//! URL actions.
use crate::core::action::availability::AvailabilityRule;
use crate::core::action::bundle::{ActionBundle, ActionSpec};
use crate::core::action::handler::{ActionHandler, ExecutionOutput};
use crate::core::context::{ContextValue, ResolvedContext};
use crate::core::session::facts::CLIPBOARD;
use anyhow::{bail, Result};
use anywhere_platform::Platform;
use anywhere_protocol::*;

enum UrlAction {
    Open,
    Copy,
}

impl ActionHandler for UrlAction {
    fn execute(
        &self,
        context: &ResolvedContext,
        platform: &dyn Platform,
    ) -> Result<ExecutionOutput> {
        let ContextValue::Url(url) = &context.value else {
            bail!("URL context required");
        };
        let services = crate::features::host_services::for_feature(super::descriptor(), platform)?;
        match self {
            Self::Open => services.open_url(url.as_str())?,
            Self::Copy => services.copy_text(url.as_str())?,
        }
        Ok(ExecutionOutput::dismiss())
    }
}

pub fn bundle() -> ActionBundle {
    ActionBundle {
        group: crate::features::groups::web(),
        actions: vec![
            ActionSpec {
                localized_titles: &[("zh", "在默认浏览器中打开")],
                id: "core.url.open",
                title: "Open in Default Browser",
                accepts: URL,
                handler: &UrlAction::Open,
                availability: AvailabilityRule::Enabled,
                base_priority: 30,
                icon: "globe",
                aliases: &["browser", "open"],
                keywords: &["link"],
                primary_action: true,
            },
            ActionSpec {
                localized_titles: &[("zh", "复制网址")],
                id: "core.url.copy",
                title: "Copy URL",
                accepts: URL,
                handler: &UrlAction::Copy,
                availability: AvailabilityRule::hide_if(CLIPBOARD),
                base_priority: 20,
                icon: "copy-url",
                aliases: &["copy", "link", "clipboard"],
                keywords: &["url"],
                primary_action: false,
            },
        ],
    }
}
