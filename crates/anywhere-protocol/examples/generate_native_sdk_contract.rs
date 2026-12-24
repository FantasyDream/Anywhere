use anywhere_protocol::native_bridge::{
    NativeEvent, NativeResponse, MAX_CONTROL_BYTES, MAX_FORMULA_UTF16, MAX_HIGHLIGHT_SPANS,
    MAX_HIGHLIGHT_UTF16, MAX_RECOGNITION_BYTES, MAX_RESOLVER_RESULTS, MAX_RESULT_COUNT,
    MAX_TEXT_BYTES,
};
use serde_json::{json, Value};
use std::{error::Error, path::Path};

fn schema<T: schemars::JsonSchema>() -> Result<Value, serde_json::Error> {
    serde_json::to_value(schemars::schema_for!(T))
}

fn main() -> Result<(), Box<dyn Error>> {
    let check = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        _ => return Err("expected no arguments or --check".into()),
    };
    let event = schema::<NativeEvent>()?;
    let response = schema::<NativeResponse>()?;
    let limits = json!({
        "MAX_TEXT_BYTES": MAX_TEXT_BYTES,
        "MAX_CONTROL_BYTES": MAX_CONTROL_BYTES,
        "MAX_RECOGNITION_BYTES": MAX_RECOGNITION_BYTES,
        "MAX_FORMULA_UTF16": MAX_FORMULA_UTF16,
        "MAX_HIGHLIGHT_UTF16": MAX_HIGHLIGHT_UTF16,
        "MAX_HIGHLIGHT_SPANS": MAX_HIGHLIGHT_SPANS,
        "MAX_RESULT_COUNT": MAX_RESULT_COUNT,
        "MAX_RESOLVER_RESULTS": MAX_RESOLVER_RESULTS,
    });
    let value = serde_json::to_string_pretty(&json!({
        "protocol": "native/1",
        "limits": limits,
        "NativeEvent": event,
        "NativeResponse": response,
    }))? + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/native-plugin-bridge.schema.json");
    if check {
        if std::fs::read_to_string(&path)?.replace("\r\n", "\n") != value {
            return Err(
                "native-plugin-bridge.schema.json drift; run generate_native_sdk_contract".into(),
            );
        }
    } else {
        std::fs::write(&path, value)?;
    }
    println!("Native SDK contract OK");
    Ok(())
}
