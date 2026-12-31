//! Developer-only native package inspection. Never approves or executes code.
use anyhow::{ensure, Context, Result};
use anywhere_plugin::native::VerifiedNativePackage;

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        arguments.len() == 1,
        "usage: inspect_native_package <package.awplugin>"
    );
    let file = std::fs::File::open(&arguments[0]).context("open native package")?;
    let package = VerifiedNativePackage::read(file)?;
    let commands: Vec<_> = package
        .manifest()
        .commands
        .iter()
        .map(|command| {
            serde_json::json!({
                "id": command.id,
                "runtime": command.runtime,
                "actionId": package.action_id(&command.id)
            })
        })
        .collect();
    let bytes: u64 = package.assets().map(|asset| asset.size()).sum();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "id": package.manifest().id,
            "version": package.manifest().version,
            "contentDigest": package.digest(),
            "commands": commands,
            "resolvers": package.manifest().resolvers.len(),
            "assetCount": package.assets().count(),
            "expandedBytes": bytes,
            "approved": false,
            "installed": false
        }))?
    );
    Ok(())
}
