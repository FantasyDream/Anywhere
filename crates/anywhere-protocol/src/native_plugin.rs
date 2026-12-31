use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 1;
pub const API_VERSION: &str = "1";
pub const DEFAULT_DEBOUNCE_MS: u32 = 300;
pub const MAX_DEBOUNCE_MS: u32 = 5000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativePluginManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    pub platforms: Vec<NativePlatform>,
    pub entry: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub permissions: Vec<NativePermission>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub storage_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolvers: Vec<NativeResolver>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<NativeCommand>,
}

impl NativePluginManifest {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema_version != SCHEMA_VERSION {
            return Err("unsupported native plugin schema version");
        }
        if self.api_version != API_VERSION {
            return Err("unsupported native plugin API version");
        }
        for command in &self.commands {
            command.validate_input_policy()?;
            match (command.runtime, command.page.as_ref()) {
                (NativeCommandRuntime::Workspace, Some(page)) => page.validate()?,
                (NativeCommandRuntime::Workspace, None) => {
                    return Err("workspace command requires a page");
                }
                (NativeCommandRuntime::Background, Some(_)) => {
                    return Err("background command cannot declare a page");
                }
                (NativeCommandRuntime::Background, None) => {}
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NativePlatform {
    Macos,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(tag = "name", deny_unknown_fields)]
pub enum NativePermission {
    #[serde(rename = "context.read")]
    ContextRead { types: Vec<String> },
    #[serde(rename = "clipboard.writeText")]
    ClipboardWriteText {},
    #[serde(rename = "storage.local")]
    LocalStorage { keys: Vec<String> },
    #[serde(rename = "network.https")]
    Https { domains: Vec<String> },
}

impl NativePermission {
    pub fn name(&self) -> &'static str {
        match self {
            Self::ContextRead { .. } => "context.read",
            Self::ClipboardWriteText {} => "clipboard.writeText",
            Self::Https { .. } => "network.https",
            Self::LocalStorage { .. } => "storage.local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeResolver {
    pub id: String,
    pub accepts: Vec<String>,
    pub produces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localized_titles: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts: Vec<String>,
    pub input_policy: NativeInputPolicy,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_input_match: bool,
    pub entrypoint: String,
    pub runtime: NativeCommandRuntime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<NativeWorkspacePage>,
}

impl NativeCommand {
    pub fn validate_input_policy(&self) -> Result<(), &'static str> {
        match self.input_policy {
            NativeInputPolicy::None if !self.accepts.is_empty() => {
                Err("none inputPolicy cannot declare accepts")
            }
            NativeInputPolicy::Optional if self.accepts.is_empty() => {
                Err("optional inputPolicy requires accepted types")
            }
            NativeInputPolicy::Required if self.accepts.is_empty() => {
                Err("required inputPolicy requires accepted types")
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum NativeInputPolicy {
    None,
    Optional,
    Required,
}

impl NativeInputPolicy {
    pub const fn allows_blank_input(self) -> bool {
        matches!(self, Self::None | Self::Optional)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum NativeCommandRuntime {
    Background,
    Workspace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeWorkspacePage {
    pub modes: Vec<NativeMode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<NativeAction>,
    #[serde(
        default = "default_debounce_ms",
        skip_serializing_if = "is_default_debounce_ms",
        deserialize_with = "deserialize_debounce_ms"
    )]
    pub debounce_ms: u32,
}

impl Default for NativeWorkspacePage {
    fn default() -> Self {
        Self {
            modes: Vec::new(),
            actions: Vec::new(),
            debounce_ms: DEFAULT_DEBOUNCE_MS,
        }
    }
}

impl NativeWorkspacePage {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.debounce_ms > MAX_DEBOUNCE_MS {
            return Err("workspace debounce exceeds 5000 ms");
        }
        Ok(())
    }
}

fn default_debounce_ms() -> u32 {
    DEFAULT_DEBOUNCE_MS
}

fn is_default_debounce_ms(value: &u32) -> bool {
    *value == DEFAULT_DEBOUNCE_MS
}

fn deserialize_debounce_ms<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = u32::deserialize(deserializer)?;
    if value > MAX_DEBOUNCE_MS {
        return Err(serde::de::Error::custom(
            "workspace debounce must be between 0 and 5000 ms",
        ));
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeMode {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localized_titles: BTreeMap<String, String>,
    pub prefix: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeAction {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub localized_titles: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    pub kind: NativeActionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum NativeActionKind {
    Plugin,
    CopyResult,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn manifest_json() -> Value {
        json!({
            "schemaVersion": 1,
            "id": "dev.example.native-tool",
            "name": "Native Tool",
            "version": "0.1.0",
            "apiVersion": "1",
            "platforms": ["macos", "windows"],
            "entry": "bundle.mjs",
            "permissions": [
                {"name": "context.read", "types": ["core.text"]},
                {"name": "clipboard.writeText"},
                {"name": "storage.local", "keys": ["indent"]}
            ],
            "storageKeys": ["indent"],
            "resolvers": [{
                "id": "json-document",
                "accepts": ["core.text"],
                "produces": ["plugin.dev.example.native-tool.json"]
            }],
            "commands": [
                {
                    "id": "open",
                    "title": "Open",
                    "accepts": ["core.text"],
                    "inputPolicy": "optional",
                    "entrypoint": "open",
                    "runtime": "workspace",
                    "page": {
                        "modes": [{
                            "id": "jsonpath",
                            "title": "JSONPath",
                            "prefix": "$"
                        }],
                        "actions": [{
                            "id": "copy",
                            "title": "Copy",
                            "shortcut": "Mod+Shift+C",
                            "kind": "copyResult"
                        }]
                    }
                },
                {
                    "id": "copy.compact",
                    "title": "Copy Compact",
                    "inputPolicy": "none",
                    "entrypoint": "copyCompact",
                    "runtime": "background"
                }
            ]
        })
    }

    #[test]
    fn manifest_roundtrips_and_omits_default_fields() {
        let value = manifest_json();
        let manifest: NativePluginManifest = serde_json::from_value(value).unwrap();
        manifest.validate().unwrap();

        assert_eq!(
            manifest.commands[0].page.as_ref().unwrap().debounce_ms,
            DEFAULT_DEBOUNCE_MS
        );
        assert_eq!(
            manifest.permissions[1],
            NativePermission::ClipboardWriteText {}
        );

        let encoded = serde_json::to_value(&manifest).unwrap();
        let page = encoded["commands"][0]["page"].as_object().unwrap();
        assert!(!page.contains_key("debounceMs"));
        let command = encoded["commands"][1].as_object().unwrap();
        for omitted in [
            "localizedTitles",
            "subtitle",
            "icon",
            "keywords",
            "accepts",
            "requireInputMatch",
            "page",
        ] {
            assert!(!command.contains_key(omitted), "serialized {omitted}");
        }
        assert_eq!(encoded["commands"][0]["inputPolicy"], json!("optional"));
        assert_eq!(encoded["commands"][1]["inputPolicy"], json!("none"));
        assert_eq!(
            encoded["permissions"][1],
            json!({"name": "clipboard.writeText"})
        );

        let decoded: NativePluginManifest = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn debounce_bounds_are_enforced() {
        for debounce in [0, 300, MAX_DEBOUNCE_MS] {
            let page: NativeWorkspacePage =
                serde_json::from_value(json!({"modes": [], "debounceMs": debounce})).unwrap();
            assert_eq!(page.debounce_ms, debounce);
            page.validate().unwrap();
        }
        let error = serde_json::from_value::<NativeWorkspacePage>(
            json!({"modes": [], "debounceMs": MAX_DEBOUNCE_MS + 1}),
        )
        .unwrap_err();
        assert!(error.to_string().contains("between 0 and 5000"));
    }

    #[test]
    fn workspace_commands_require_pages_and_background_commands_forbid_them() {
        let mut manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.commands[0].page = None;
        assert!(manifest.validate().is_err());

        let mut manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.commands[1].page = Some(NativeWorkspacePage::default());
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn input_policy_and_accepts_must_stay_consistent() {
        let manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.validate().unwrap();

        let mut manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.commands[0].input_policy = NativeInputPolicy::None;
        assert_eq!(
            manifest.validate(),
            Err("none inputPolicy cannot declare accepts")
        );

        let mut manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.commands[0].accepts.clear();
        assert_eq!(
            manifest.validate(),
            Err("optional inputPolicy requires accepted types")
        );

        let mut manifest: NativePluginManifest = serde_json::from_value(manifest_json()).unwrap();
        manifest.commands[1].input_policy = NativeInputPolicy::Required;
        assert_eq!(
            manifest.validate(),
            Err("required inputPolicy requires accepted types")
        );
    }

    #[test]
    fn unknown_fields_are_rejected_at_each_manifest_level() {
        let mut cases = Vec::new();

        let mut manifest = manifest_json();
        manifest["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["permissions"][0]["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["resolvers"][0]["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["allowEmpty"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["requireContext"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["page"]["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["page"]["modes"][0]["extra"] = json!(true);
        cases.push(manifest);

        let mut manifest = manifest_json();
        manifest["commands"][0]["page"]["actions"][0]["extra"] = json!(true);
        cases.push(manifest);

        for value in cases {
            assert!(serde_json::from_value::<NativePluginManifest>(value).is_err());
        }
    }
}
