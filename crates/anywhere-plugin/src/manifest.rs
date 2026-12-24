use crate::web::path;
use anyhow::{ensure, Context, Result};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_COMMANDS: usize = 32;
pub(crate) const MAX_RESOLVERS: usize = 16;

pub(crate) fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

pub(crate) fn language_tag(value: &str) -> bool {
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

pub(crate) fn namespace(value: &str) -> bool {
    value.contains('.') && value.split('.').all(segment)
}

pub(crate) fn segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

pub(crate) fn validate_package_header<P: Ord>(
    id: &str,
    name: &str,
    version: &str,
    platforms: &[P],
    icon: Option<&str>,
    reserved_roots: &[&str],
    kind: &str,
) -> Result<()> {
    ensure!(namespace(id) && id.len() <= 160, "invalid {kind} plugin id");
    ensure!(
        !reserved_roots.contains(&id.split('.').next().unwrap_or_default()),
        "reserved {kind} plugin id"
    );
    ensure!(label(name, 200), "invalid {kind} plugin name");
    ensure!(version.len() <= 128, "invalid package version");
    semver::Version::parse(version).context("invalid package version")?;
    ensure!(
        !platforms.is_empty() && platforms.len() <= 2,
        "invalid {kind} platforms"
    );
    let unique_platforms: BTreeSet<_> = platforms.iter().collect();
    ensure!(
        unique_platforms.len() == platforms.len(),
        "duplicate {kind} platform"
    );
    if let Some(icon) = icon {
        path::validate(icon)?;
        ensure!(icon.ends_with(".png"), "{kind} icon must be PNG");
    }
    Ok(())
}

pub(crate) fn validate_localized(values: &BTreeMap<String, String>, what: &str) -> Result<()> {
    ensure!(values.len() <= 32, "too many localized {what} values");
    let mut languages = BTreeSet::new();
    for (language, value) in values {
        ensure!(
            language_tag(language)
                && languages.insert(language.to_ascii_lowercase())
                && label(value, 200),
            "invalid or duplicate localized {what}"
        );
    }
    Ok(())
}

pub(crate) fn validate_unique_types(
    types: &[String],
    minimum: usize,
    maximum: usize,
    kind: &str,
) -> Result<()> {
    ensure!(
        types.len() >= minimum && types.len() <= maximum,
        "invalid {kind} Context type count"
    );
    let mut seen = BTreeSet::new();
    for type_id in types {
        ensure!(
            namespace(type_id) && type_id.len() <= 160 && seen.insert(type_id),
            "invalid or duplicate {kind} Context type"
        );
    }
    Ok(())
}

pub(crate) fn validate_context_projection_types(
    types: &[String],
    prefix: &str,
    kind: &str,
) -> Result<()> {
    validate_unique_types(types, 1, 16, kind)?;
    ensure!(
        types.iter().all(|type_id| type_id.starts_with(prefix)
            || matches!(
                type_id.as_str(),
                anywhere_protocol::TEXT
                    | anywhere_protocol::URL
                    | anywhere_protocol::FILE
                    | anywhere_protocol::DIRECTORY
                    | anywhere_protocol::FILE_SELECTION
            )),
        "unsupported {kind} Context projection type"
    );
    Ok(())
}

pub(crate) fn validate_keywords(keywords: &[String], kind: &str) -> Result<()> {
    ensure!(keywords.len() <= 16, "too many {kind} keywords");
    let mut seen = BTreeSet::new();
    for keyword in keywords {
        ensure!(
            label(keyword, 100) && seen.insert(keyword),
            "invalid or duplicate {kind} keyword"
        );
    }
    Ok(())
}
