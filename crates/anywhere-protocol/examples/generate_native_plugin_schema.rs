use anywhere_protocol::native_plugin::{
    NativePluginManifest, API_VERSION, MAX_DEBOUNCE_MS, SCHEMA_VERSION,
};
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    const MAX_PERMISSIONS: u32 = 16;
    const MAX_STORAGE_KEYS: u32 = 16;
    const MAX_RESOLVERS: u32 = 16;
    const MAX_COMMANDS: u32 = 32;
    const MAX_MODES: u32 = 6;
    const MAX_ACTIONS: u32 = 16;

    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let check = match arguments.as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("expected no arguments or --check".into()),
    };
    let mut schema = serde_json::to_value(schemars::schema_for!(NativePluginManifest))?;
    schema["properties"]["schemaVersion"]["const"] = SCHEMA_VERSION.into();
    schema["properties"]["apiVersion"]["const"] = API_VERSION.into();
    schema["properties"]["permissions"]["maxItems"] = MAX_PERMISSIONS.into();
    schema["properties"]["storageKeys"]["maxItems"] = MAX_STORAGE_KEYS.into();
    schema["properties"]["resolvers"]["maxItems"] = MAX_RESOLVERS.into();
    schema["properties"]["commands"]["maxItems"] = MAX_COMMANDS.into();
    let page = &mut schema["$defs"]["NativeWorkspacePage"]["properties"];
    page["modes"]["maxItems"] = MAX_MODES.into();
    page["actions"]["maxItems"] = MAX_ACTIONS.into();
    page["debounceMs"]["maximum"] = MAX_DEBOUNCE_MS.into();

    let mut editor = schema.clone();
    editor["properties"]["$schema"] = serde_json::json!({ "type": "string" });
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    for (name, value) in [
        ("native-plugin-manifest.schema.json", schema),
        ("native-plugin-manifest-editor.schema.json", editor),
    ] {
        let path = resources.join(name);
        let value = serde_json::to_string_pretty(&value)? + "\n";
        if check {
            if std::fs::read_to_string(&path)?.replace("\r\n", "\n") != value {
                return Err(format!("{name} drift; run generate_native_plugin_schema").into());
            }
        } else {
            std::fs::write(&path, value)?;
        }
    }
    println!("Native plugin Manifest schema OK");
    Ok(())
}
