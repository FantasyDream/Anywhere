use super::{path, MAX_MANIFEST_BYTES};
use crate::manifest::{
    label, segment, validate_context_projection_types, validate_keywords, validate_localized,
    validate_package_header, validate_unique_types, MAX_COMMANDS, MAX_RESOLVERS,
};
use anyhow::{ensure, Context, Result};
use anywhere_protocol::web_plugin::{
    PluginRuntime, WebPermission, WebPluginManifest, API_VERSION, MAX_PERMISSIONS, SCHEMA_VERSION,
};
use std::collections::BTreeSet;

pub fn parse_manifest(bytes: &[u8]) -> Result<WebPluginManifest> {
    ensure!(
        bytes.len() <= MAX_MANIFEST_BYTES,
        "Web manifest exceeds 128 KiB"
    );
    // Derived structs reject duplicate/unknown fields; serde_json bounds recursion.
    let manifest = serde_json::from_slice(bytes).context("invalid Web manifest JSON")?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Repeat at registration: protocol DTOs can also be constructed without JSON.
pub fn validate_manifest(manifest: &WebPluginManifest) -> Result<()> {
    ensure!(
        manifest.schema_version == SCHEMA_VERSION,
        "unsupported Web schema"
    );
    ensure!(
        manifest.api_version == API_VERSION,
        "unsupported Web API version; rebuild the package with the Anywhere API {API_VERSION} SDK"
    );
    validate_package_header(
        &manifest.id,
        &manifest.name,
        &manifest.version,
        &manifest.platforms,
        manifest.icon.as_deref(),
        &["core", "anywhere", "first-party", "web", "plugin"],
        "Web",
    )?;
    if !manifest.entry.is_empty() {
        path::validate(&manifest.entry)?;
        ensure!(
            manifest.entry.ends_with(".html"),
            "Web entry must be local HTML"
        );
    }
    let prefix = format!("plugin.{}.", manifest.id);
    if let Some(background) = &manifest.background {
        path::validate(&background.entry)?;
        ensure!(
            (background.entry.ends_with(".js") || background.entry.ends_with(".mjs")),
            "background entry must be compiled JavaScript"
        );
        ensure!(
            background.resolvers.len() <= MAX_RESOLVERS,
            "too many background resolvers"
        );
        let mut ids = BTreeSet::new();
        for resolver in &background.resolvers {
            ensure!(
                segment(&resolver.id)
                    && ids.insert(&resolver.id)
                    && export_name(&resolver.entrypoint),
                "invalid or duplicate resolver"
            );
            validate_unique_types(&resolver.accepts, 1, 8, "Web")?;
            validate_unique_types(&resolver.produces, 1, 8, "Web")?;
            ensure!(
                resolver
                    .produces
                    .iter()
                    .all(|kind| kind.starts_with(&prefix)),
                "resolver types must belong to the plugin namespace"
            );
            ensure!(
                resolver.accepts.iter().all(|kind| {
                    manifest.permissions.iter().any(|permission|
                matches!(permission, WebPermission::ContextRead { types } if types.contains(kind)))
                }),
                "resolvers require context.read for their input types"
            );
        }
    }
    validate_permissions(manifest, &prefix)?;
    ensure!(
        manifest.commands.len() <= MAX_COMMANDS
            && (!manifest.commands.is_empty()
                || manifest
                    .background
                    .as_ref()
                    .is_some_and(|b| !b.resolvers.is_empty())),
        "expected 1..32 Web commands"
    );
    let mut commands = BTreeSet::new();
    for command in &manifest.commands {
        ensure!(
            segment(&command.id) && commands.insert(&command.id),
            "invalid or duplicate Web command id"
        );
        ensure!(
            match command.runtime {
                PluginRuntime::Webview => segment(&command.entrypoint),
                PluginRuntime::Background | PluginRuntime::List => {
                    export_name(&command.entrypoint)
                }
            },
            "invalid plugin entrypoint"
        );
        ensure!(
            match command.runtime {
                PluginRuntime::Webview => !manifest.entry.is_empty(),
                PluginRuntime::Background | PluginRuntime::List => manifest.background.is_some(),
            },
            "command runtime has no entry resource"
        );
        ensure!(label(&command.title, 200), "invalid Web command title");
        validate_localized(&command.localized_titles, "Web title")?;
        ensure!(
            command
                .subtitle
                .as_deref()
                .is_none_or(|text| label(text, 200)),
            "invalid Web command subtitle"
        );
        ensure!(
            command.icon.as_deref().is_none_or(|icon| label(icon, 64)),
            "invalid Web command icon"
        );
        validate_keywords(&command.keywords, "Web")?;
        ensure!(
            !command.require_context || !command.accepts.is_empty(),
            "required Context needs accepted types"
        );
        validate_unique_types(&command.accepts, 0, 16, "Web")?;
        let matchers: BTreeSet<_> = command.input_matchers.iter().collect();
        ensure!(
            matchers.len() <= 8 && matchers.len() == command.input_matchers.len(),
            "invalid or duplicate Web input matcher"
        );
        ensure!(
            !command.require_input_match || !matchers.is_empty(),
            "required Web input matching needs inputMatchers"
        );
        if !matchers.is_empty() {
            ensure!(
                command
                    .accepts
                    .iter()
                    .any(|kind| kind == anywhere_protocol::TEXT),
                "Web input matchers require accepting core.text"
            );
            ensure!(manifest.permissions.iter().any(|permission| matches!(permission,
                WebPermission::ContextRead { types } if types.iter().any(|kind| kind == anywhere_protocol::TEXT))),
                "Web input matchers require context.read for core.text");
        }
    }
    Ok(())
}

fn validate_permissions(manifest: &WebPluginManifest, prefix: &str) -> Result<()> {
    ensure!(
        manifest.permissions.len() <= MAX_PERMISSIONS,
        "too many Web permissions"
    );
    let mut permissions = BTreeSet::new();
    for permission in &manifest.permissions {
        ensure!(
            permissions.insert(permission.name()),
            "duplicate Web permission"
        );
        if let WebPermission::ContextRead { types } = permission {
            validate_context_projection_types(types, prefix, "Web")?;
        }
        if let WebPermission::UrlOpen { origins } = permission {
            super::urls::validate_origins(origins)?;
        }
    }
    if permissions.contains("resources.read") || permissions.contains("preview.open") {
        ensure!(
            manifest.permissions.iter().any(|permission| matches!(
                permission,
                WebPermission::ContextRead { types } if types.iter().any(|kind| kind == anywhere_protocol::FILE)
            )) && manifest.commands.iter().any(|command| command.accepts.iter().any(|kind| kind == anywhere_protocol::FILE)),
            "file grants require context.read for core.file and a command that accepts it"
        );
    }
    Ok(())
}

fn export_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphabetic()
                || matches!(byte, b'_' | b'$')
                || (index > 0 && byte.is_ascii_digit())
        })
}
