//! First-party ephemeral session scratchpad (`core.text_pad.open`).
use crate::{
    core::{
        action::{
            availability::AvailabilityRule,
            bundle::{ActionBundle, ActionSpec},
            group::{groups, ActionGroup},
            handler::{ActionHandler, ExecutionOutput},
        },
        context::ResolvedContext,
    },
    features::{contribution::FeatureContribution, descriptor::FeatureDescriptor, BuiltinFeature},
};
use anywhere_protocol::{extension::ExtensionCapability as Capability, HostView};

pub const ACTION_ID: &str = "core.text_pad.open";
pub const PAGE_ID: &str = "text.pad";

pub struct Feature;

const DESCRIPTOR: FeatureDescriptor = FeatureDescriptor::new(
    "text_pad",
    "Text Pad",
    &[Capability::ClipboardWrite, Capability::RenderUi],
);

struct OpenTextPad;

impl ActionHandler for OpenTextPad {
    fn execute(
        &self,
        _: &ResolvedContext,
        _: &dyn anywhere_platform::Platform,
    ) -> anyhow::Result<ExecutionOutput> {
        Ok(ExecutionOutput::view(HostView::NativeTool {
            id: PAGE_ID.into(),
            input: String::new(),
        }))
    }
}

impl BuiltinFeature for Feature {
    fn descriptor(&self) -> &'static FeatureDescriptor {
        &DESCRIPTOR
    }

    fn contribution(&self) -> FeatureContribution {
        FeatureContribution::new(
            DESCRIPTOR.id,
            vec![ActionBundle {
                group: ActionGroup {
                    id: groups::TOOLS.into(),
                    title: "Tools".into(),
                    icon: Some("file-text".into()),
                },
                actions: vec![ActionSpec {
                    localized_titles: &[("zh", "文本草稿")],
                    id: ACTION_ID,
                    title: "Text Pad",
                    accepts: crate::features::tools::ENTRY_CONTEXT,
                    handler: &OpenTextPad,
                    availability: AvailabilityRule::Enabled,
                    base_priority: 25,
                    icon: "file-text",
                    aliases: &[
                        "textpad",
                        "scratchpad",
                        "notes",
                        "文本草稿",
                        "草稿本",
                        "便签",
                    ],
                    keywords: &["text", "pad", "draft", "note"],
                    primary_action: false,
                }],
            }],
            vec![],
        )
    }
}
