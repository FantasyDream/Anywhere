use crate::archive::{PackageManifest, VerifiedAsset, VerifiedPackage};
use anyhow::{ensure, Context, Result};
use anywhere_protocol::web_plugin::WebPluginManifest;
use std::collections::BTreeMap;

pub type VerifiedWebPackage = VerifiedPackage<WebPluginManifest>;

impl PackageManifest for WebPluginManifest {
    const LABEL: &'static str = "Web";
    const DIGEST_PREFIX: &'static [u8] = b"anywhere-web-package-v1\0";

    fn allowed_asset(name: &str) -> bool {
        crate::web::path::allowed_asset(name)
    }

    fn parse(bytes: &[u8], assets: &BTreeMap<String, VerifiedAsset>) -> Result<Self> {
        let manifest = super::parse_manifest(bytes)?;
        ensure!(
            manifest.entry.is_empty() || assets.contains_key(&manifest.entry),
            "missing Web entry resource"
        );
        if let Some(background) = &manifest.background {
            let asset = assets
                .get(&background.entry)
                .context("missing background entry resource")?;
            ensure!(
                asset.size() <= 256 * 1024,
                "background bundle exceeds 256 KiB"
            );
        }
        Ok(manifest)
    }

    fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
}

impl VerifiedWebPackage {
    pub fn action_id(&self, command: &str) -> Option<String> {
        self.manifest()
            .commands
            .iter()
            .any(|item| item.id == command)
            .then(|| format!("web:{}:{command}", self.manifest().id))
    }
}
