use super::MAX_MANIFEST_BYTES;
use crate::manifest::{
    label, segment, validate_context_projection_types, validate_keywords, validate_localized,
    validate_package_header, validate_unique_types, MAX_COMMANDS, MAX_RESOLVERS,
};
use crate::web::path;
use anyhow::{ensure, Context, Result};
use anywhere_protocol::native_plugin::{
    NativeActionKind, NativeCommandRuntime, NativePermission, NativePluginManifest, API_VERSION,
    MAX_DEBOUNCE_MS, SCHEMA_VERSION,
};
use std::collections::BTreeSet;

const MAX_PERMISSIONS: usize = 16;
const MAX_STORAGE_KEYS: usize = 16;
const MAX_MODES: usize = 6;
const MAX_ACTIONS: usize = 16;

pub fn parse_manifest(bytes: &[u8]) -> Result<NativePluginManifest> {
    ensure!(
        bytes.len() <= MAX_MANIFEST_BYTES,
        "native manifest exceeds 128 KiB"
    );
    let manifest = serde_json::from_slice(bytes).context("invalid native manifest JSON")?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

pub fn validate_manifest(manifest: &NativePluginManifest) -> Result<()> {
    manifest
        .validate()
        .map_err(anyhow::Error::msg)
        .context("invalid native manifest")?;
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported native schema"
    );
    ensure!(
        manifest.api_version == API_VERSION,
        "unsupported native API version; rebuild with the Anywhere API {API_VERSION} SDK"
    );
    validate_package_header(
        &manifest.id,
        &manifest.name,
        &manifest.version,
        &manifest.platforms,
        manifest.icon.as_deref(),
        &["core", "anywhere", "first-party", "web", "native", "plugin"],
        "native",
    )?;
    path::validate(&manifest.entry)?;
    ensure!(
        manifest.entry.ends_with(".js") || manifest.entry.ends_with(".mjs"),
        "native entry must be one compiled JavaScript bundle"
    );

    let prefix = format!("plugin.{}.", manifest.id);
    validate_storage(manifest)?;
    validate_permissions(manifest, &prefix)?;
    validate_resolvers(manifest, &prefix)?;
    validate_commands(manifest, &prefix)?;
    ensure!(
        !manifest.commands.is_empty() || !manifest.resolvers.is_empty(),
        "expected at least one native command or resolver"
    );
    Ok(())
}

fn validate_storage(manifest: &NativePluginManifest) -> Result<()> {
    ensure!(
        manifest.storage_keys.len() <= MAX_STORAGE_KEYS,
        "too many native storage keys"
    );
    let mut keys = BTreeSet::new();
    for key in &manifest.storage_keys {
        ensure!(
            segment(key) && keys.insert(key),
            "invalid or duplicate native storage key"
        );
    }
    Ok(())
}

fn validate_permissions(manifest: &NativePluginManifest, prefix: &str) -> Result<()> {
    ensure!(
        manifest.permissions.len() <= MAX_PERMISSIONS,
        "too many native permissions"
    );
    let mut names = BTreeSet::new();
    for permission in &manifest.permissions {
        ensure!(
            names.insert(permission.name()),
            "duplicate native permission"
        );
        match permission {
            NativePermission::ContextRead { types } => {
                validate_context_projection_types(types, prefix, "native")?;
            }
            NativePermission::LocalStorage { keys } => {
                ensure!(
                    !keys.is_empty() && keys.len() <= MAX_STORAGE_KEYS,
                    "invalid native storage permission keys"
                );
                let mut seen = BTreeSet::new();
                for key in keys {
                    ensure!(
                        segment(key) && seen.insert(key) && manifest.storage_keys.contains(key),
                        "native storage permission key must be declared in storageKeys"
                    );
                }
            }
            NativePermission::Https { domains } => {
                let mut seen = BTreeSet::new();
                ensure!(
                    (1..=8).contains(&domains.len()),
                    "expected 1 to 8 HTTPS domains"
                );
                for domain in domains {
                    ensure!(
                        valid_domain(domain) && seen.insert(domain),
                        "invalid or duplicate HTTPS domain"
                    );
                }
            }
            NativePermission::ClipboardWriteText {} => {}
        }
    }
    for key in &manifest.storage_keys {
        ensure!(
            manifest.permissions.iter().any(|permission| {
                matches!(permission, NativePermission::LocalStorage { keys } if keys.contains(key))
            }),
            "declared storage key lacks storage.local permission"
        );
    }
    Ok(())
}

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_lowercase()) && tld.len() >= 2)
        && !domain.ends_with(".localhost")
        && !domain.ends_with(".local")
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn validate_resolvers(manifest: &NativePluginManifest, prefix: &str) -> Result<()> {
    ensure!(
        manifest.resolvers.len() <= MAX_RESOLVERS,
        "too many native resolvers"
    );
    let mut ids = BTreeSet::new();
    for resolver in &manifest.resolvers {
        ensure!(
            segment(&resolver.id) && ids.insert(&resolver.id),
            "invalid or duplicate native resolver id"
        );
        validate_unique_types(&resolver.accepts, 1, 8, "native")?;
        validate_unique_types(&resolver.produces, 1, 8, "native")?;
        ensure!(
            resolver
                .produces
                .iter()
                .all(|type_id| type_id.starts_with(prefix)),
            "resolver types must belong to the plugin namespace"
        );
        ensure!(
            resolver
                .accepts
                .iter()
                .all(|type_id| context_granted(manifest, type_id)),
            "resolvers require context.read for their input types"
        );
    }
    Ok(())
}

fn validate_commands(manifest: &NativePluginManifest, _prefix: &str) -> Result<()> {
    ensure!(
        manifest.commands.len() <= MAX_COMMANDS,
        "too many native commands"
    );
    let mut ids = BTreeSet::new();
    let mut workspace_count = 0usize;
    for command in &manifest.commands {
        ensure!(
            segment(&command.id) && ids.insert(&command.id),
            "invalid or duplicate native command id"
        );
        ensure!(segment(&command.entrypoint), "invalid native entrypoint");
        ensure!(label(&command.title, 200), "invalid native command title");
        validate_localized(&command.localized_titles, "native command title")?;
        ensure!(
            command
                .subtitle
                .as_deref()
                .is_none_or(|value| label(value, 200)),
            "invalid native command subtitle"
        );
        ensure!(
            command.icon.as_deref().is_none_or(|value| label(value, 64)),
            "invalid native command icon"
        );
        validate_keywords(&command.keywords, "native")?;
        validate_unique_types(&command.accepts, 0, 16, "native")?;
        ensure!(
            command
                .accepts
                .iter()
                .all(|type_id| context_granted(manifest, type_id)),
            "native commands require context.read for every accepted type"
        );
        ensure!(
            !command.require_input_match,
            "native commands use typed Context requirements rather than host input matchers"
        );
        match command.runtime {
            NativeCommandRuntime::Background => {
                ensure!(
                    command.page.is_none(),
                    "background command cannot declare a page"
                );
            }
            NativeCommandRuntime::Workspace => {
                workspace_count += 1;
                ensure!(
                    workspace_count == 1,
                    "a native plugin may declare at most one workspace"
                );
                let page = command
                    .page
                    .as_ref()
                    .context("workspace command requires a page")?;
                page.validate().map_err(anyhow::Error::msg)?;
                ensure!(
                    !page.modes.is_empty() && page.modes.len() <= MAX_MODES,
                    "workspace requires 1..6 modes"
                );
                validate_modes(page)?;
                ensure!(
                    page.actions.len() <= MAX_ACTIONS,
                    "too many workspace actions"
                );
                validate_actions(page)?;
            }
        }
    }
    Ok(())
}

fn validate_modes(page: &anywhere_protocol::native_plugin::NativeWorkspacePage) -> Result<()> {
    let mut ids = BTreeSet::new();
    for mode in &page.modes {
        ensure!(
            segment(&mode.id) && ids.insert(&mode.id),
            "invalid or duplicate workspace mode id"
        );
        ensure!(label(&mode.title, 100), "invalid workspace mode title");
        validate_localized(&mode.localized_titles, "workspace mode title")?;
        ensure!(
            mode.prefix.len() <= 64 && !mode.prefix.chars().any(char::is_control),
            "invalid workspace prefix"
        );
    }
    ensure!(
        page.debounce_ms <= MAX_DEBOUNCE_MS,
        "workspace debounce exceeds 5000 ms"
    );
    Ok(())
}

fn validate_actions(page: &anywhere_protocol::native_plugin::NativeWorkspacePage) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut copy_results = 0usize;
    for action in &page.actions {
        ensure!(
            segment(&action.id) && ids.insert(&action.id),
            "invalid or duplicate workspace action id"
        );
        ensure!(label(&action.title, 100), "invalid workspace action title");
        validate_localized(&action.localized_titles, "workspace action title")?;
        ensure!(
            action.icon.as_deref().is_none_or(|value| label(value, 64)),
            "invalid workspace action icon"
        );
        ensure!(
            action
                .shortcut
                .as_deref()
                .is_none_or(|value| label(value, 64)),
            "invalid workspace action shortcut"
        );
        if action.kind == NativeActionKind::CopyResult {
            copy_results += 1;
        }
    }
    ensure!(
        copy_results <= 1,
        "workspace may declare at most one copyResult action"
    );
    Ok(())
}

fn context_granted(manifest: &NativePluginManifest, type_id: &str) -> bool {
    manifest.permissions.iter().any(|permission| {
        matches!(permission, NativePermission::ContextRead { types } if types.iter().any(|allowed| allowed == type_id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> serde_json::Value {
        json!({
            "schemaVersion": 1,
            "id": "dev.example.native-tool",
            "name": "Native Tool",
            "version": "0.1.0",
            "apiVersion": "1",
            "platforms": ["macos", "windows"],
            "entry": "dist/plugin.js",
            "permissions": [
                {"name": "context.read", "types": ["core.text", "plugin.dev.example.native-tool.json"]},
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
                    "accepts": ["plugin.dev.example.native-tool.json"],
                    "inputPolicy": "optional",
                    "entrypoint": "open",
                    "runtime": "workspace",
                    "page": {
                        "modes": [{"id": "formula", "title": "Formula", "prefix": "$"}],
                        "actions": [{"id": "copy", "title": "Copy", "kind": "copyResult"}],
                        "debounceMs": 300
                    }
                },
                {
                    "id": "copy-format",
                    "title": "Copy formatted",
                    "accepts": ["plugin.dev.example.native-tool.json"],
                    "inputPolicy": "required",
                    "entrypoint": "copy-format",
                    "runtime": "background"
                }
            ]
        })
    }

    #[test]
    fn https_grants_require_distinct_exact_domains() {
        let mut value = manifest();
        for domains in [
            json!([]),
            json!(["*.example.org"]),
            json!(["127.0.0.1"]),
            json!(["host.local"]),
            json!(["a.org", "a.org"]),
            json!(["a.org:443"]),
        ] {
            let mut invalid = value.clone();
            invalid["permissions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name":"network.https","domains":domains}));
            assert!(parse_manifest(&serde_json::to_vec(&invalid).unwrap()).is_err());
        }
        value["permissions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"network.https","domains":["api.example.org"]}));
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_ok());
    }

    #[test]
    fn valid_native_manifest_is_accepted() {
        let bytes = serde_json::to_vec(&manifest()).unwrap();
        let parsed = parse_manifest(&bytes).unwrap();
        assert_eq!(parsed.id, "dev.example.native-tool");
        assert_eq!(parsed.resolvers.len(), 1);
        assert_eq!(parsed.commands.len(), 2);
    }

    #[test]
    fn permissions_and_storage_keys_must_match() {
        let mut value = manifest();
        value["permissions"][2]["keys"] = json!(["other"]);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["permissions"].as_array_mut().unwrap().remove(0);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["resolvers"][0]["produces"] = json!(["plugin.dev.example.other.json"]);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn workspace_and_background_constraints_are_enforced() {
        let mut value = manifest();
        value["commands"][0]["page"]["debounceMs"] = json!(5001);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["commands"][0]["inputPolicy"] = json!("none");
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["commands"][1]["accepts"] = json!([]);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["commands"][1]["requireInputMatch"] = json!(true);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn legacy_input_flags_are_rejected() {
        let mut value = manifest();
        value["commands"][0]
            .as_object_mut()
            .unwrap()
            .remove("inputPolicy");
        value["commands"][0]["allowEmpty"] = json!(true);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());

        let mut value = manifest();
        value["commands"][1]
            .as_object_mut()
            .unwrap()
            .remove("inputPolicy");
        value["commands"][1]["requireContext"] = json!(true);
        assert!(parse_manifest(&serde_json::to_vec(&value).unwrap()).is_err());
    }
}
