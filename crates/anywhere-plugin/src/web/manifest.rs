use super::{path, MAX_MANIFEST_BYTES};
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
    ensure!(
        namespace(&manifest.id) && manifest.id.len() <= 160,
        "invalid Web plugin id"
    );
    ensure!(
        !["core", "anywhere", "first-party", "web", "plugin"]
            .contains(&manifest.id.split('.').next().unwrap_or_default()),
        "reserved Web plugin id"
    );
    ensure!(label(&manifest.name, 200), "invalid Web plugin name");
    ensure!(manifest.version.len() <= 128, "invalid package version");
    semver::Version::parse(&manifest.version).context("invalid package version")?;
    ensure!(
        !manifest.platforms.is_empty() && manifest.platforms.len() <= 2,
        "invalid Web platforms"
    );
    let platforms: BTreeSet<_> = manifest.platforms.iter().collect();
    ensure!(
        platforms.len() == manifest.platforms.len(),
        "duplicate Web platform"
    );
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
            background.resolvers.len() <= 16,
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
            unique_types(&resolver.accepts)?;
            unique_types(&resolver.produces)?;
            ensure!(
                !resolver.accepts.is_empty()
                    && resolver.accepts.len() <= 8
                    && !resolver.produces.is_empty()
                    && resolver.produces.len() <= 8,
                "invalid resolver types"
            );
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
    if let Some(icon) = &manifest.icon {
        path::validate(icon)?;
        ensure!(icon.ends_with(".png"), "Web icon must be PNG");
    }
    validate_permissions(manifest, &prefix)?;
    ensure!(
        manifest.commands.len() <= 32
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
        ensure!(
            command.localized_titles.len() <= 32,
            "too many localized Web titles"
        );
        let mut languages = BTreeSet::new();
        for (language, title) in &command.localized_titles {
            ensure!(
                language_tag(language)
                    && languages.insert(language.to_ascii_lowercase())
                    && label(title, 200),
                "invalid or duplicate localized Web title"
            );
        }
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
        ensure!(command.keywords.len() <= 16, "too many Web keywords");
        let mut keywords = BTreeSet::new();
        for keyword in &command.keywords {
            ensure!(
                label(keyword, 100) && keywords.insert(keyword),
                "invalid or duplicate Web keyword"
            );
        }
        ensure!(command.accepts.len() <= 16, "too many Web context matchers");
        ensure!(
            !command.require_context || !command.accepts.is_empty(),
            "required Context needs accepted types"
        );
        unique_types(&command.accepts)?;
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
            ensure!(
                !types.is_empty() && types.len() <= 16,
                "invalid Context projection types"
            );
            unique_types(types)?;
            ensure!(
                types.iter().all(|kind| kind.starts_with(prefix)
                    || matches!(
                        kind.as_str(),
                        anywhere_protocol::TEXT
                            | anywhere_protocol::URL
                            | anywhere_protocol::FILE
                            | anywhere_protocol::DIRECTORY
                            | anywhere_protocol::FILE_SELECTION
                    )),
                "unsupported Context projection type"
            );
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

fn unique_types(types: &[String]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for kind in types {
        ensure!(
            namespace(kind) && kind.len() <= 160 && seen.insert(kind),
            "invalid or duplicate Web context type"
        );
    }
    Ok(())
}

fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn language_tag(value: &str) -> bool {
    let mut parts = value.split('-');
    value.len() <= 35
        && parts.next().is_some_and(|language| {
            (2..=8).contains(&language.len())
                && language.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

fn namespace(value: &str) -> bool {
    value.contains('.') && value.split('.').all(segment)
}

fn segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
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
