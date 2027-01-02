//! Cross-platform built-in system commands (lock screen, sleep display, local IP, system settings).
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
use anyhow::{bail, Result};
use anywhere_platform::{Platform, SystemCommand};
use anywhere_protocol::extension::ExtensionCapability as Capability;
use std::{net::UdpSocket, sync::Arc};

const SYSTEM_COMMAND_CONTEXT: &str = "core.system.command";

pub struct Feature;

pub const DESCRIPTOR: FeatureDescriptor = FeatureDescriptor::new(
    "system_commands",
    "System Commands",
    &[Capability::ProcessStart, Capability::ClipboardWrite],
);

pub fn descriptor() -> &'static FeatureDescriptor {
    &DESCRIPTOR
}

#[derive(Clone, Copy)]
enum BuiltinSystemCommand {
    Os(SystemCommand),
    CopyLocalIp,
}

struct CommandEntry {
    id: &'static str,
    title: &'static str,
    zh_title: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    aliases: &'static [&'static str],
    keywords: &'static [&'static str],
    command: BuiltinSystemCommand,
}

const COMMANDS: &[CommandEntry] = &[
    CommandEntry {
        id: "core.system.lock_screen",
        title: "Lock Screen",
        zh_title: "锁定屏幕",
        subtitle: "System · Lock current session",
        icon: "system-lock",
        aliases: &["lock", "lock screen", "锁屏", "锁定屏幕"],
        keywords: &["system", "security", "screen", "安全"],
        command: BuiltinSystemCommand::Os(SystemCommand::LockScreen),
    },
    CommandEntry {
        id: "core.system.sleep_display",
        title: "Sleep Display",
        zh_title: "关闭显示器",
        subtitle: "System · Turn off display immediately",
        icon: "system-display",
        aliases: &[
            "sleep display",
            "screen off",
            "息屏",
            "关闭显示器",
            "关闭屏幕",
        ],
        keywords: &["system", "monitor", "display", "sleep", "休眠"],
        command: BuiltinSystemCommand::Os(SystemCommand::SleepDisplay),
    },
    CommandEntry {
        id: "core.system.copy_local_ip",
        title: "Copy Local IP Address",
        zh_title: "复制本机 IP 地址",
        subtitle: "System · Copy active LAN IPv4 address",
        icon: "system-network",
        aliases: &["ip", "local ip", "lan ip", "本机ip", "内网ip", "复制ip"],
        keywords: &["network", "address", "ipv4", "网络"],
        command: BuiltinSystemCommand::CopyLocalIp,
    },
    CommandEntry {
        id: "core.system.settings",
        title: "System Settings",
        zh_title: "打开系统设置",
        subtitle: "System · Open OS settings",
        icon: "system-settings",
        aliases: &["system settings", "preferences", "系统设置", "控制面板"],
        keywords: &["settings", "os", "system", "偏好设置"],
        command: BuiltinSystemCommand::Os(SystemCommand::OpenSystemSettings),
    },
    CommandEntry {
        id: "core.system.network_settings",
        title: "Network Settings",
        zh_title: "打开网络设置",
        subtitle: "System · Wi-Fi & Ethernet settings",
        icon: "system-network",
        aliases: &["network", "wifi", "网络设置", "无线网络"],
        keywords: &["settings", "internet", "vpn", "网络"],
        command: BuiltinSystemCommand::Os(SystemCommand::OpenNetworkSettings),
    },
    CommandEntry {
        id: "core.system.bluetooth_settings",
        title: "Bluetooth Settings",
        zh_title: "打开蓝牙设置",
        subtitle: "System · Manage Bluetooth devices",
        icon: "system-bluetooth",
        aliases: &["bluetooth", "蓝牙", "蓝牙设置"],
        keywords: &["settings", "devices", "headphones", "设备"],
        command: BuiltinSystemCommand::Os(SystemCommand::OpenBluetoothSettings),
    },
    CommandEntry {
        id: "core.system.display_settings",
        title: "Display Settings",
        zh_title: "打开显示器设置",
        subtitle: "System · Resolution & arrangement",
        icon: "system-display",
        aliases: &["display", "monitor", "显示器", "显示器设置", "分辨率"],
        keywords: &["settings", "screen", "scale", "屏幕"],
        command: BuiltinSystemCommand::Os(SystemCommand::OpenDisplaySettings),
    },
    CommandEntry {
        id: "core.system.sound_settings",
        title: "Sound Settings",
        zh_title: "打开声音设置",
        subtitle: "System · Audio input & output",
        icon: "system-sound",
        aliases: &["sound", "audio", "volume", "声音", "声音设置", "音量"],
        keywords: &["settings", "microphone", "speaker", "音频"],
        command: BuiltinSystemCommand::Os(SystemCommand::OpenSoundSettings),
    },
];

struct SystemCommandAction(BuiltinSystemCommand);

impl ActionHandler for SystemCommandAction {
    fn execute(
        &self,
        _context: &ResolvedContext,
        platform: &dyn Platform,
    ) -> Result<ExecutionOutput> {
        let services = crate::features::host_services::for_feature(descriptor(), platform)?;
        match self.0 {
            BuiltinSystemCommand::Os(command) => {
                services.run_system_command(command)?;
            }
            BuiltinSystemCommand::CopyLocalIp => {
                let ip = detect_local_ipv4()?;
                services.copy_text(&ip)?;
            }
        }
        Ok(ExecutionOutput::dismiss())
    }
}

/// Discover the active outbound LAN IPv4 via kernel routing table without sending packets.
pub(crate) fn detect_local_ipv4() -> Result<String> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    if socket.connect("8.8.8.8:80").is_ok() || socket.connect("1.1.1.1:80").is_ok() {
        let ip = socket.local_addr()?.ip();
        if !ip.is_unspecified() {
            return Ok(ip.to_string());
        }
    }
    bail!("no active local IPv4 address available")
}

fn definition(entry: &CommandEntry) -> ActionDefinition {
    ActionDefinition {
        localized_titles: [("zh".into(), entry.zh_title.into())].into(),
        id: entry.id.into(),
        title: entry.title.into(),
        subtitle: Some(entry.subtitle.into()),
        shortcut: None,
        accepts: vec![anywhere_protocol::ContextMatcher {
            type_id: SYSTEM_COMMAND_CONTEXT.into(),
        }],
        executor: ActionExecutor::Native(ActionHandlerRef::owned(SystemCommandAction(
            entry.command,
        ))),
        availability: AvailabilityRule::Enabled,
        base_priority: 20,
        icon: entry.icon.into(),
        group_id: "tools".into(),
        aliases: entry.aliases.iter().map(|s| (*s).to_owned()).collect(),
        keywords: entry.keywords.iter().map(|s| (*s).to_owned()).collect(),
        owning_app: None,
        menu_path: vec![],
        primary_action: false,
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
        let actions: Vec<ActionDefinition> = COMMANDS.iter().map(definition).collect();
        let mut registry = ActionRegistry::default();
        for action in &actions {
            registry.register_owned(action.clone(), Some(descriptor().id))?;
        }
        Ok(FeatureBindings {
            actions,
            sources: crate::core::search::candidate_source::SourceSet {
                synchronous: vec![Arc::new(SystemCommandSource { registry })],
                ..Default::default()
            },
        })
    }
}

struct SystemCommandSource {
    registry: ActionRegistry,
}

impl CandidateSource for SystemCommandSource {
    fn id(&self) -> &'static str {
        "system_commands"
    }

    fn candidates(&self, search: &SearchContext<'_>) -> Vec<Candidate> {
        if search.scope_id.is_some() || search.query.is_empty() {
            return vec![];
        }
        let ranking = search.ranking;
        let matcher = ActionMatcher::new(
            &self.registry,
            ranking.usage,
            ranking.facts,
            ranking.now,
            |_| 0,
        );
        let mut results = Vec::new();
        for entry in COMMANDS {
            let mut aliases: Vec<String> = entry.aliases.iter().map(|s| (*s).to_owned()).collect();
            aliases.push(entry.zh_title.to_owned());
            let keywords: Vec<String> = entry.keywords.iter().map(|s| (*s).to_owned()).collect();
            let level = SearchFields::new(entry.title, &aliases, &keywords).matched(search.query);
            if level.is_none() {
                continue;
            }
            let context = ResolvedContext::new(
                SYSTEM_COMMAND_CONTEXT,
                ContextValue::Text(entry.id.into()),
                ContextSource::UserInput,
                "system_commands",
            );
            for mut candidate in matcher
                .match_actions(&Query::parse(""), &[context])
                .into_iter()
                .filter(|c| c.presentation.command_id.as_deref() == Some(entry.id))
            {
                candidate.presentation.score = crate::core::ranking::score::score(
                    level,
                    true,
                    ContextSource::UserInput,
                    0,
                    0,
                    (ranking.usage)(entry.id, SYSTEM_COMMAND_CONTEXT),
                    ranking.now,
                );
                candidate.presentation.section_label = Some("System".into());
                results.push(candidate);
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::search::candidate_source::SourceRanking;

    #[test]
    fn system_command_source_matches_english_chinese_and_pinyin() {
        let mut services = FeatureServices::new(Err("unused".into()));
        let bindings = Feature.bind_services(&mut services).unwrap();
        let source = &bindings.sources.synchronous[0];

        for (raw, expected_id) in [
            ("lock screen", "core.system.lock_screen"),
            ("锁屏", "core.system.lock_screen"),
            ("本机ip", "core.system.copy_local_ip"),
            ("蓝牙", "core.system.bluetooth_settings"),
        ] {
            let query = Query::parse(raw);
            let hits = source.candidates(&SearchContext {
                query: &query,
                contexts: &[],
                scope_id: None,
                ranking: SourceRanking::default(),
                should_continue: None,
            });
            assert!(
                hits.iter()
                    .any(|c| c.presentation.command_id.as_deref() == Some(expected_id)),
                "query {raw:?} did not match {expected_id}"
            );
        }
    }
}
