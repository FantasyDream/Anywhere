use crate::archive::{PackageManifest, VerifiedAsset, VerifiedPackage};
use anyhow::{ensure, Context, Result};
use anywhere_protocol::native_plugin::NativePluginManifest;
use std::collections::BTreeMap;

pub const MAX_NATIVE_BUNDLE_BYTES: u64 = 512 * 1024;

pub type VerifiedNativePackage = VerifiedPackage<NativePluginManifest>;

impl PackageManifest for NativePluginManifest {
    const LABEL: &'static str = "native package";
    const DIGEST_PREFIX: &'static [u8] = b"anywhere-native-package-v1\0";

    fn allowed_asset(name: &str) -> bool {
        crate::web::path::allowed_native_asset(name)
    }

    fn parse(bytes: &[u8], assets: &BTreeMap<String, VerifiedAsset>) -> Result<Self> {
        let manifest = super::parse_manifest(bytes)?;
        let entry = assets
            .get(&manifest.entry)
            .context("missing native plugin entry resource")?;
        ensure!(
            entry.size() <= MAX_NATIVE_BUNDLE_BYTES,
            "native plugin bundle exceeds 512 KiB"
        );
        Ok(manifest)
    }

    fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
}

impl VerifiedNativePackage {
    pub fn action_id(&self, command: &str) -> Option<String> {
        self.manifest()
            .commands
            .iter()
            .any(|item| item.id == command)
            .then(|| format!("native:{}:{command}", self.manifest().id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::CompressionMethod;

    fn archive(manifest: &serde_json::Value, entry: &[u8]) -> Vec<u8> {
        let cursor = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated);
        zip.start_file("manifest.json", options).unwrap();
        zip.write_all(&serde_json::to_vec(manifest).unwrap())
            .unwrap();
        zip.start_file("dist/plugin.js", options).unwrap();
        zip.write_all(entry).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn manifest() -> serde_json::Value {
        serde_json::json!({
            "schemaVersion": 1,
            "id": "dev.example.native-tool",
            "name": "Native Tool",
            "version": "0.1.0",
            "apiVersion": "1",
            "platforms": ["macos", "windows"],
            "entry": "dist/plugin.js",
            "permissions": [],
            "commands": [{
                "id": "run",
                "title": "Run",
                "accepts": [],
                "inputPolicy": "none",
                "entrypoint": "run",
                "runtime": "background"
            }]
        })
    }

    #[test]
    fn verified_package_has_a_stable_native_digest_and_asset_access() {
        let bytes = archive(&manifest(), b"export default {}");
        let package = VerifiedNativePackage::read(Cursor::new(bytes.clone())).unwrap();
        assert_eq!(package.digest().len(), 64);
        assert_eq!(
            package.read_asset("dist/plugin.js", 1024).unwrap(),
            b"export default {}"
        );
        assert_eq!(
            package.action_id("run").as_deref(),
            Some("native:dev.example.native-tool:run")
        );
        let reopened = VerifiedNativePackage::read(Cursor::new(bytes)).unwrap();
        assert_eq!(package.digest(), reopened.digest());
    }

    #[test]
    fn oversized_bundle_and_unknown_asset_are_rejected() {
        let bytes = archive(
            &manifest(),
            &vec![b'x'; MAX_NATIVE_BUNDLE_BYTES as usize + 1],
        );
        assert!(VerifiedNativePackage::read(Cursor::new(bytes)).is_err());
        let package =
            VerifiedNativePackage::read(Cursor::new(archive(&manifest(), b"export {}"))).unwrap();
        assert!(package.read_asset("dist/missing.js", 1024).is_err());
    }
}
