//! Developer-only conformance check for a native plugin package under real QuickJS.
use anyhow::{ensure, Context, Result};
use anywhere_core::application::native_plugins::runtime::{
    run_native_event, NativeCurrent, NativeHostError, NativeRuntimeHost, DEFAULT_CPU_BUDGET,
    INTERACTIVE_CPU_BUDGET, INTERACTIVE_STACK_BUDGET, RESOLVER_STACK_BUDGET,
};
use anywhere_plugin::native::VerifiedNativePackage;
use anywhere_protocol::native_bridge::{
    NativeCommandResult, NativeComputeReply, NativeComputeRequest, NativeContext, NativeEvent,
    NativeResponse, NativeSelection, NativeSelectionDirection, TextHandle, MAX_TEXT_BYTES,
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Buffers {
    next: u64,
    values: BTreeMap<String, String>,
}

struct Host {
    buffers: Mutex<Buffers>,
    indent: u8,
}

impl NativeRuntimeHost for Host {
    fn read(&self, handle: &TextHandle) -> std::result::Result<String, NativeHostError> {
        self.buffers
            .lock()
            .ok()
            .and_then(|buffers| buffers.values.get(&handle.id).cloned())
            .ok_or(NativeHostError::InvalidHandle)
    }

    fn write(&self, text: &str) -> std::result::Result<TextHandle, NativeHostError> {
        let mut buffers = self
            .buffers
            .lock()
            .map_err(|_| NativeHostError::HostFailure)?;
        buffers.next += 1;
        let id = format!("buffer-{}", buffers.next);
        buffers.values.insert(id.clone(), text.to_owned());
        Ok(TextHandle {
            id,
            generation: 1,
            bytes: u32::try_from(text.len()).map_err(|_| NativeHostError::TooLarge)?,
        })
    }

    fn call(&self, method: &str, params: Value) -> std::result::Result<Value, NativeHostError> {
        if method == "storage.get" && params.get("key").and_then(Value::as_str) == Some("indent") {
            return Ok(Value::from(self.indent));
        }
        Err(NativeHostError::PermissionDenied)
    }
}

fn handle(host: &Host, text: &str) -> Result<TextHandle> {
    host.write(text).map_err(anyhow::Error::from)
}

fn resolve_json(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    sample: &str,
) -> Result<()> {
    let resolved = run_native_event(
        source,
        &NativeEvent::Resolve {
            request_id: "resolve-1".into(),
            resolver_id: "json-document".into(),
            input: NativeContext {
                type_id: Some("core.text".into()),
                value: None,
                text: Some(handle(host, sample)?),
            },
        },
        host.clone(),
        current.clone(),
    )?;
    let resolved: NativeResponse = serde_json::from_value(resolved)?;
    resolved
        .validate_for_plugin("dev.anywhere.json-workspace")
        .map_err(anyhow::Error::msg)?;
    ensure!(
        matches!(resolved, NativeResponse::Resolve { ref result, .. } if result.len() == 1),
        "resolver did not produce one JSON Context"
    );
    Ok(())
}

fn compute(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    request_id: &str,
    input: &str,
    mode: &str,
    formula: &str,
) -> Result<NativeComputeReply> {
    compute_with_flag(
        source, host, current, request_id, input, mode, formula, false,
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_with_flag(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    request_id: &str,
    input: &str,
    mode: &str,
    formula: &str,
    source_formatted: bool,
) -> Result<NativeComputeReply> {
    compute_with_options(
        source,
        host,
        current,
        request_id,
        input,
        mode,
        formula,
        source_formatted,
        NativeSelection {
            start: 0,
            end: 0,
            direction: NativeSelectionDirection::None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_with_options(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    request_id: &str,
    input: &str,
    mode: &str,
    formula: &str,
    source_formatted: bool,
    selection: NativeSelection,
) -> Result<NativeComputeReply> {
    let computed = run_native_event(
        source,
        &NativeEvent::Compute {
            request_id: request_id.into(),
            request: NativeComputeRequest {
                source: handle(host, input)?,
                mode: mode.into(),
                formula: formula.into(),
                indentation: 2,
                selection,
                source_formatted,
            },
        },
        host.clone(),
        current.clone(),
    )
    .with_context(|| format!("native compute failed for {request_id}"))?;
    let computed: NativeResponse = serde_json::from_value(computed)?;
    computed
        .validate_for_plugin("dev.anywhere.json-workspace")
        .map_err(anyhow::Error::msg)?;
    let NativeResponse::Compute { result, .. } = computed else {
        anyhow::bail!("unexpected compute response");
    };
    Ok(result)
}

fn output_text(host: &Host, reply: &NativeComputeReply) -> Result<String> {
    let output = reply.output.as_ref().context("missing compute output")?;
    Ok(host.read(output)?)
}

fn repeated_array(count: usize) -> String {
    let mut text = String::with_capacity(count * 2 + 1);
    text.push('[');
    for index in 0..count {
        if index > 0 {
            text.push(',');
        }
        text.push('0');
    }
    text.push(']');
    text
}

fn nested_array(depth: usize) -> String {
    let mut text = String::with_capacity(depth * 2 + 1);
    text.extend(std::iter::repeat_n('[', depth));
    text.push('0');
    text.extend(std::iter::repeat_n(']', depth));
    text
}

fn object_dense(count: usize) -> String {
    let mut text = String::with_capacity(count * 18 + 2);
    text.push('[');
    for index in 0..count {
        if index > 0 {
            text.push(',');
        }
        text.push_str(r#"{"a":123,"b":"v"}"#);
    }
    text.push(']');
    text
}

fn check_jsonpath(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    sample: &str,
) -> Result<()> {
    let result = compute(
        source,
        host,
        current,
        "compute-1",
        sample,
        "jsonpath",
        "$.users[*].name",
    )?;
    ensure!(result.count == Some(2), "JSONPath count mismatch");
    ensure!(
        result.formatted.is_some(),
        "JSONPath should format the source"
    );
    ensure!(
        !result.spans.is_empty(),
        "small document should keep highlight spans"
    );
    ensure!(
        !result.output_spans.is_empty(),
        "small JSONPath result should keep output highlight spans"
    );
    ensure!(
        output_text(host, &result)? == "[\n  \"Ada\",\n  \"林\"\n]",
        "JSONPath output mismatch"
    );
    Ok(())
}

fn check_javascript(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    sample: &str,
) -> Result<()> {
    let length = compute(
        source,
        host,
        current,
        "js-length",
        sample,
        "javascript",
        "this.users.length",
    )?;
    ensure!(
        length.count == Some(1),
        "JavaScript length count mismatch: {length:?}"
    );
    ensure!(
        !length.spans.is_empty(),
        "JavaScript should keep highlight spans"
    );
    ensure!(
        output_text(host, &length)? == "2",
        "JavaScript length output mismatch"
    );

    let names = compute(
        source,
        host,
        current,
        "js-names",
        sample,
        "javascript",
        "this.users.map(x => x.name)",
    )?;
    ensure!(names.count == Some(1), "JavaScript map count mismatch");
    ensure!(
        output_text(host, &names)? == "[\n  \"Ada\",\n  \"林\"\n]",
        "JavaScript map output mismatch"
    );

    let empty = compute(source, host, current, "js-empty", sample, "javascript", "")?;
    ensure!(
        output_text(host, &empty)?
            == "{\n  \"users\": [\n    {\n      \"name\": \"Ada\"\n    },\n    {\n      \"name\": \"林\"\n    }\n  ]\n}",
        "JavaScript empty formula output mismatch"
    );
    let rounded = compute(
        source,
        host,
        current,
        "unsafe-js-literal",
        r#"[{"id":9007199254740992}]"#,
        "javascript",
        "this.filter(x => x.id === 9007199254740993)",
    )?;
    ensure!(
        rounded.output.is_none()
            && rounded
                .diagnostics
                .iter()
                .any(|d| d.message.contains("numeric precision")),
        "rounded JavaScript ID must not match: {rounded:?}"
    );
    Ok(())
}

fn check_nesting(source: &str, host: &Arc<Host>, current: &NativeCurrent) -> Result<()> {
    let nested128 = nested_array(128);
    resolve_json(source, host, current, &nested128)?;
    let jsonpath = compute(
        source,
        host,
        current,
        "depth-jsonpath",
        &nested128,
        "jsonpath",
        "$[0]",
    )?;
    ensure!(
        jsonpath.formatted.is_some(),
        "128-level input should format: {:?}",
        jsonpath.diagnostics
    );
    ensure!(
        jsonpath.count == Some(1),
        "128-level JSONPath count mismatch: {:?}",
        jsonpath.diagnostics
    );
    ensure!(
        output_text(host, &jsonpath)?.starts_with("[\n"),
        "128-level JSONPath should return the nested child"
    );

    let javascript = compute(
        source,
        host,
        current,
        "depth-javascript",
        &nested128,
        "javascript",
        "this.length",
    )?;
    ensure!(
        javascript.formatted.is_some(),
        "128-level JavaScript input should format"
    );
    ensure!(
        javascript.count == Some(1) && output_text(host, &javascript)? == "1",
        "128-level JavaScript calculation mismatch"
    );

    let nested129 = nested_array(129);
    let rejected = compute(
        source,
        host,
        current,
        "depth-129",
        &nested129,
        "jsonpath",
        "$[0]",
    )?;
    ensure!(
        rejected.formatted.is_none() && rejected.output.is_none(),
        "129-level input should not produce a document or result"
    );
    let diagnostic = rejected
        .diagnostics
        .first()
        .context("129-level input should return a diagnostic")?;
    ensure!(
        diagnostic.message.contains("Nesting exceeds 128 levels"),
        "129-level input should fail the explicit depth guard, got: {}",
        diagnostic.message
    );
    Ok(())
}

fn check_formatted_reuse(source: &str, host: &Arc<Host>, current: &NativeCurrent) -> Result<()> {
    let input = "[1, 0]";
    let reused = compute_with_flag(
        source,
        host,
        current,
        "formatted-reuse",
        input,
        "jsonpath",
        "$",
        true,
    )?;
    ensure!(
        reused.formatted.is_none() && output_text(host, &reused)? == input,
        "sourceFormatted should reuse the unchanged formatted body"
    );
    let reformatted = compute(
        source,
        host,
        current,
        "formatted-normal",
        input,
        "jsonpath",
        "$",
    )?;
    ensure!(
        reformatted.formatted.is_some(),
        "normal compute should format non-canonical input"
    );
    Ok(())
}

fn check_large_document(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
) -> Result<(Duration, Duration)> {
    let array = repeated_array(49_999);
    let query_started = Instant::now();
    let query = compute(
        source,
        host,
        current,
        "large-49999-query",
        &array,
        "jsonpath",
        "$[0]",
    )?;
    let query_elapsed = query_started.elapsed();
    ensure!(
        query.count == Some(1) && output_text(host, &query)? == "0",
        "49,999-element query mismatch"
    );
    ensure!(
        query.formatted.is_some(),
        "49,999-element document should format"
    );
    ensure!(
        query_elapsed < INTERACTIVE_CPU_BUDGET,
        "49,999-element query took {query_elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );

    let root_started = Instant::now();
    let root = compute(
        source,
        host,
        current,
        "large-49999-root",
        &array,
        "jsonpath",
        "$",
    )?;
    let root_elapsed = root_started.elapsed();
    ensure!(
        root.count == Some(1),
        "49,999-element root query count mismatch"
    );
    ensure!(
        root.formatted.is_some() && root.formatted == root.output,
        "root query should reuse the formatted handle"
    );
    ensure!(
        root_elapsed < INTERACTIVE_CPU_BUDGET,
        "49,999-element root query took {root_elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );

    let over = repeated_array(50_001);
    let rejected = compute(
        source,
        host,
        current,
        "large-50001",
        &over,
        "jsonpath",
        "$[0]",
    )?;
    ensure!(
        rejected.formatted.is_some() && rejected.output.is_none(),
        "50,001-element input should format but reject the query"
    );
    let diagnostic = rejected
        .diagnostics
        .first()
        .context("50,001-element input should return a diagnostic")?;
    ensure!(
        diagnostic.message.contains("too many values"),
        "50,001-element input should hit the value limit, got: {}",
        diagnostic.message
    );
    Ok((query_elapsed, root_elapsed))
}

fn check_one_mebibyte_string(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
) -> Result<Duration> {
    let content = "a".repeat(MAX_TEXT_BYTES - 2);
    let text = format!("\"{content}\"");
    ensure!(
        text.len() == MAX_TEXT_BYTES,
        "1 MiB fixture has the wrong size"
    );
    let started = Instant::now();
    let result = compute(
        source,
        host,
        current,
        "one-mebibyte",
        &text,
        "jsonpath",
        "$",
    )?;
    let elapsed = started.elapsed();
    ensure!(result.count == Some(1), "1 MiB root query count mismatch");
    ensure!(
        output_text(host, &result)? == text,
        "1 MiB string changed during the root query"
    );
    ensure!(
        elapsed < INTERACTIVE_CPU_BUDGET,
        "1 MiB root query took {elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );
    Ok(elapsed)
}

fn check_large_highlight(source: &str, host: &Arc<Host>, current: &NativeCurrent) -> Result<()> {
    let large = format!(
        "[{}]",
        (0..1801)
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let result = compute(source, host, current, "large-1", &large, "javascript", "")?;
    ensure!(
        result.formatted.is_some(),
        "large array should still format"
    );
    ensure!(result.count == Some(1), "large array count mismatch");
    ensure!(
        result.spans.is_empty(),
        "oversized highlight response should downgrade spans"
    );
    ensure!(
        result.output_spans.is_empty(),
        "oversized highlight response should downgrade output spans"
    );
    let output = output_text(host, &result)?;
    ensure!(
        output.starts_with("[\n  0,\n  1,") && output.ends_with("1800\n]"),
        "large array output mismatch"
    );
    Ok(())
}

fn check_object_dense(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
) -> Result<(Duration, Duration, Duration)> {
    let sample = object_dense(15_000);
    ensure!(
        sample.len() == 270_001,
        "object-dense fixture has the wrong raw size"
    );
    let expected = "{\n  \"a\": 123,\n  \"b\": \"v\"\n}";

    let started = Instant::now();
    let plain = compute(
        source,
        host,
        current,
        "object-dense",
        &sample,
        "jsonpath",
        "$[0]",
    )?;
    let plain_elapsed = started.elapsed();
    ensure!(
        plain.formatted.is_some(),
        "15,000-object input should format: {:?}",
        plain.diagnostics
    );
    ensure!(
        plain.count == Some(1) && output_text(host, &plain)? == expected,
        "15,000-object query mismatch: {plain:?}"
    );
    ensure!(
        plain_elapsed < INTERACTIVE_CPU_BUDGET,
        "15,000-object query took {plain_elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );

    let started = Instant::now();
    let cursor = compute_with_options(
        source,
        host,
        current,
        "object-dense-cursor-1",
        &sample,
        "jsonpath",
        "$[0]",
        false,
        NativeSelection {
            start: 1,
            end: 1,
            direction: NativeSelectionDirection::None,
        },
    )?;
    let cursor_elapsed = started.elapsed();
    ensure!(
        cursor.formatted.is_some(),
        "15,000-object cursor query should format: {:?}",
        cursor.diagnostics
    );
    ensure!(
        cursor.count == Some(1) && output_text(host, &cursor)? == expected,
        "15,000-object cursor query mismatch: {cursor:?}"
    );
    ensure!(
        cursor.selection.is_some(),
        "cursor mapping should be returned for the formatted document"
    );
    ensure!(
        cursor_elapsed < INTERACTIVE_CPU_BUDGET,
        "15,000-object cursor query took {cursor_elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );

    let started = Instant::now();
    let javascript = compute(
        source,
        host,
        current,
        "object-dense-javascript",
        &sample,
        "javascript",
        "this.length",
    )?;
    let javascript_elapsed = started.elapsed();
    ensure!(
        javascript.formatted.is_some(),
        "15,000-object JavaScript input should format: {:?}",
        javascript.diagnostics
    );
    ensure!(
        javascript.count == Some(1) && output_text(host, &javascript)? == "15000",
        "15,000-object JavaScript query mismatch: {javascript:?}"
    );
    ensure!(
        javascript_elapsed < INTERACTIVE_CPU_BUDGET,
        "15,000-object JavaScript query took {javascript_elapsed:?}, exceeding interactive limit {INTERACTIVE_CPU_BUDGET:?}"
    );
    Ok((plain_elapsed, cursor_elapsed, javascript_elapsed))
}

fn check_command(
    source: &str,
    host: &Arc<Host>,
    current: &NativeCurrent,
    sample: &str,
) -> Result<()> {
    let command = run_native_event(
        source,
        &NativeEvent::Command {
            request_id: "command-1".into(),
            command_id: "copy-format".into(),
            input: NativeContext {
                type_id: Some("plugin.dev.anywhere.json-workspace.json".into()),
                value: None,
                text: Some(handle(host, sample)?),
            },
        },
        host.clone(),
        current.clone(),
    )?;
    let command: NativeResponse = serde_json::from_value(command)?;
    command
        .validate_for_plugin("dev.anywhere.json-workspace")
        .map_err(anyhow::Error::msg)?;
    let NativeResponse::Command {
        result: NativeCommandResult {
            copied: Some(copied),
            ..
        },
        ..
    } = command
    else {
        anyhow::bail!("copy-format did not return a copied text handle");
    };
    ensure!(
        host.read(&copied)?
            == "{\n    \"users\": [\n        {\n            \"name\": \"Ada\"\n        },\n        {\n            \"name\": \"林\"\n        }\n    ]\n}",
        "copy-format output mismatch"
    );
    Ok(())
}

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        arguments.len() == 1,
        "usage: native_sdk_conformance <package.awplugin>"
    );
    let package = VerifiedNativePackage::read(std::fs::File::open(&arguments[0])?)?;
    let source = String::from_utf8(package.read_asset(
        &package.manifest().entry,
        anywhere_plugin::native::MAX_NATIVE_BUNDLE_BYTES,
    )?)?;
    let host = Arc::new(Host {
        buffers: Mutex::new(Buffers::default()),
        indent: 4,
    });
    let current: NativeCurrent = Arc::new(|| true);
    let sample = r#"{"users":[{"name":"Ada"},{"name":"林"}]}"#;

    resolve_json(&source, &host, &current, sample)?;
    check_jsonpath(&source, &host, &current, sample)?;
    check_javascript(&source, &host, &current, sample)?;
    check_nesting(&source, &host, &current)?;
    check_formatted_reuse(&source, &host, &current)?;
    let (query_elapsed, root_elapsed) = check_large_document(&source, &host, &current)?;
    let (object_dense_elapsed, object_dense_cursor_elapsed, object_dense_javascript_elapsed) =
        check_object_dense(&source, &host, &current)?;
    let one_mebibyte_elapsed = check_one_mebibyte_string(&source, &host, &current)?;
    check_large_highlight(&source, &host, &current)?;
    check_command(&source, &host, &current, sample)?;

    let millis = |duration: Duration| (duration.as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
    println!(
        "{}",
        serde_json::json!({
            "id": package.manifest().id,
            "digest": package.digest(),
            "resolve": "ok",
            "jsonpath": "ok",
            "javascript": "ok",
            "nesting": "ok",
            "formattedReuse": "ok",
            "largeDocument": "ok",
            "objectDense": "ok",
            "oneMebibyteString": "ok",
            "largeHighlight": "ok",
            "command": "ok",
            "cpuBudgetMs": DEFAULT_CPU_BUDGET.as_millis(),
            "interactiveCpuBudgetMs": INTERACTIVE_CPU_BUDGET.as_millis(),
            "resolverStackBytes": RESOLVER_STACK_BUDGET,
            "interactiveStackBytes": INTERACTIVE_STACK_BUDGET,
            "timingsMs": {
                "query49999": millis(query_elapsed),
                "root49999": millis(root_elapsed),
                "objectDense": millis(object_dense_elapsed),
                "objectDenseCursor1": millis(object_dense_cursor_elapsed),
                "objectDenseJavascript": millis(object_dense_javascript_elapsed),
                "oneMebibyte": millis(one_mebibyte_elapsed),
            }
        })
    );
    Ok(())
}
