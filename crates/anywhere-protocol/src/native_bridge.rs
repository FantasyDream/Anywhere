use serde::{Deserialize, Deserializer, Serialize};

pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
pub const MAX_CONTROL_BYTES: usize = 64 * 1024;
pub const MAX_RECOGNITION_BYTES: usize = 16 * 1024;
pub const MAX_FORMULA_UTF16: usize = 1024;
pub const MAX_HIGHLIGHT_UTF16: usize = 65_536;
pub const MAX_HIGHLIGHT_SPANS: usize = 4096;
pub const MAX_RESULT_COUNT: usize = 50_000;
pub const MAX_RESOLVER_RESULTS: usize = 16;
pub const MAX_UI_BLOCKS: usize = 16;
pub const MAX_UI_BLOCK_ITEMS: usize = 16;
pub const MAX_UI_TABLE_COLUMNS: usize = 8;
pub const MAX_UI_TABLE_ROWS: usize = 64;

macro_rules! validated_deserialize {
    ($ty:ident, $raw:ident { $($field:ident : $fty:ty),* $(,)? }) => {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct $raw {
            $($field: $fty,)*
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let raw = $raw::deserialize(deserializer)?;
                let value = Self { $($field: raw.$field,)* };
                value.validate().map_err(serde::de::Error::custom)?;
                Ok(value)
            }
        }
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TextHandle {
    pub id: String,
    pub generation: u64,
    pub bytes: u32,
}

impl TextHandle {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.id.is_empty() {
            return Err("text handle id is empty");
        }
        if self.bytes as usize > MAX_TEXT_BYTES {
            return Err("text handle exceeds 1 MiB");
        }
        Ok(())
    }
}
validated_deserialize!(
    TextHandle,
    RawTextHandle {
        id: String,
        generation: u64,
        bytes: u32
    }
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NativeSelection {
    pub start: u32,
    pub end: u32,
    pub direction: NativeSelectionDirection,
}

impl NativeSelection {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.start > self.end {
            return Err("selection start must not exceed end");
        }
        Ok(())
    }
}
validated_deserialize!(
    NativeSelection,
    RawNativeSelection {
        start: u32,
        end: u32,
        direction: NativeSelectionDirection,
    }
);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NativeSelectionDirection {
    Forward,
    Backward,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NativeTokenKind {
    Key,
    String,
    Number,
    Boolean,
    Null,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NativeHighlightSpan {
    pub start: u32,
    pub end: u32,
    pub kind: NativeTokenKind,
}

impl NativeHighlightSpan {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.start > self.end {
            return Err("highlight span start must not exceed end");
        }
        if self.end as usize > MAX_HIGHLIGHT_UTF16 {
            return Err("highlight span exceeds 65536 UTF-16 units");
        }
        Ok(())
    }
}
validated_deserialize!(
    NativeHighlightSpan,
    RawNativeHighlightSpan {
        start: u32,
        end: u32,
        kind: NativeTokenKind,
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NativeDiagnosticTarget {
    Input,
    Formula,
    General,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDiagnostic {
    pub target: NativeDiagnosticTarget,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextHandle>,
}

impl NativeContext {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(text) = &self.text {
            text.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDocument {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TextHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_formula"
    )]
    pub formula: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_indentation"
    )]
    pub indentation: Option<u8>,
}

impl NativeDocument {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(source) = &self.source {
            source.validate()?;
        }
        if let Some(formula) = &self.formula {
            validate_formula(formula)?;
        }
        if let Some(indentation) = self.indentation {
            validate_indentation(indentation)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativePasteReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<TextHandle>,
    pub consumed: bool,
}

impl NativePasteReply {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(replacement) = &self.replacement {
            replacement.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeComputeRequest {
    pub source: TextHandle,
    pub mode: String,
    #[serde(deserialize_with = "deserialize_formula")]
    pub formula: String,
    #[serde(deserialize_with = "deserialize_indentation")]
    pub indentation: u8,
    pub selection: NativeSelection,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_formatted: bool,
}

impl NativeComputeRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.source.validate()?;
        validate_formula(&self.formula)?;
        validate_indentation(self.indentation)?;
        self.selection.validate()?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NativeCalloutTone {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeMetricItem {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeKeyValueItem {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NativeBlock {
    Metrics {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        items: Vec<NativeMetricItem>,
    },
    KeyValue {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        items: Vec<NativeKeyValueItem>,
    },
    Table {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Callout {
        tone: NativeCalloutTone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        message: String,
    },
    Badges {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        items: Vec<String>,
    },
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        content: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        monospace: bool,
    },
}

impl NativeBlock {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Metrics { items, .. } => {
                if items.is_empty() || items.len() > MAX_UI_BLOCK_ITEMS {
                    return Err("metrics block requires 1 to 16 items");
                }
            }
            Self::KeyValue { items, .. } => {
                if items.is_empty() || items.len() > MAX_UI_BLOCK_ITEMS {
                    return Err("key_value block requires 1 to 16 items");
                }
            }
            Self::Table { columns, rows, .. } => {
                if columns.is_empty() || columns.len() > MAX_UI_TABLE_COLUMNS {
                    return Err("table block requires 1 to 8 columns");
                }
                if rows.len() > MAX_UI_TABLE_ROWS {
                    return Err("table block exceeds 64 rows");
                }
                if rows.iter().any(|row| row.len() != columns.len()) {
                    return Err("table row width must match column count");
                }
            }
            Self::Callout { message, .. } => {
                if message.trim().is_empty() {
                    return Err("callout message must not be empty");
                }
            }
            Self::Badges { items, .. } => {
                if items.is_empty() || items.len() > MAX_UI_BLOCK_ITEMS {
                    return Err("badges block requires 1 to 16 items");
                }
            }
            Self::Text { .. } => {}
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeComputeReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formatted: Option<TextHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<NativeSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<TextHandle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_count"
    )]
    pub count: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "deserialize_highlight_spans"
    )]
    pub spans: Vec<NativeHighlightSpan>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "deserialize_highlight_spans"
    )]
    pub output_spans: Vec<NativeHighlightSpan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<NativeDiagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<NativeBlock>,
}

impl NativeComputeReply {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(formatted) = &self.formatted {
            formatted.validate()?;
        }
        if let Some(selection) = &self.selection {
            selection.validate()?;
        }
        if let Some(output) = &self.output {
            output.validate()?;
        }
        if self
            .count
            .is_some_and(|count| count as usize > MAX_RESULT_COUNT)
        {
            return Err("result count exceeds 50000");
        }
        if self.output.is_none() && !self.output_spans.is_empty() {
            return Err("output highlight spans require an output handle");
        }
        validate_highlight_spans(&self.spans)?;
        validate_highlight_spans(&self.output_spans)?;
        if self.blocks.len() > MAX_UI_BLOCKS {
            return Err("compute reply exceeds 16 UI blocks");
        }
        for block in &self.blocks {
            block.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeActionResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<TextHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommandResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<TextHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeDerivedContext {
    pub type_id: String,
    pub value: serde_json::Value,
}

impl NativeDerivedContext {
    pub fn validate(&self) -> Result<(), &'static str> {
        let Some(remainder) = self.type_id.strip_prefix("plugin.") else {
            return Err("derived context type must be plugin namespaced");
        };
        if !valid_plugin_type_tail(remainder) {
            return Err("derived context type has an invalid namespace");
        }
        Ok(())
    }

    pub fn validate_for_plugin(&self, plugin_id: &str) -> Result<(), &'static str> {
        self.validate()?;
        if !plugin_id.contains('.') || !plugin_id.split('.').all(valid_segment) {
            return Err("invalid plugin id");
        }
        let mut expected = plugin_id.split('.');
        let mut actual = self
            .type_id
            .strip_prefix("plugin.")
            .ok_or("derived context type must be plugin namespaced")?
            .split('.');
        for segment in &mut expected {
            if actual.next() != Some(segment) {
                return Err("derived context type does not belong to the plugin");
            }
        }
        if actual.next().is_none() {
            return Err("derived context type requires a plugin-local type");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum NativeEvent {
    Resolve {
        request_id: String,
        resolver_id: String,
        input: NativeContext,
    },
    Open {
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context: Option<NativeContext>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_formula"
        )]
        formula: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_indentation"
        )]
        indentation: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<NativeSelection>,
    },
    ContextChanged {
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context: Option<NativeContext>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_formula"
        )]
        formula: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_optional_indentation"
        )]
        indentation: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<NativeSelection>,
    },
    Paste {
        request_id: String,
        source: TextHandle,
        selection: NativeSelection,
        whole_document: bool,
    },
    Compute {
        request_id: String,
        request: NativeComputeRequest,
    },
    Action {
        request_id: String,
        action_id: String,
        content_version: u64,
        source: TextHandle,
        mode: String,
        #[serde(deserialize_with = "deserialize_formula")]
        formula: String,
        #[serde(deserialize_with = "deserialize_indentation")]
        indentation: u8,
        selection: NativeSelection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        formatted: Option<TextHandle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<TextHandle>,
    },
    Command {
        request_id: String,
        command_id: String,
        input: NativeContext,
    },
    Dispose {},
}

impl NativeEvent {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Resolve { input, .. } | Self::Command { input, .. } => input.validate(),
            Self::Open {
                context,
                formula,
                indentation,
                selection,
                ..
            }
            | Self::ContextChanged {
                context,
                formula,
                indentation,
                selection,
                ..
            } => {
                if let Some(context) = context {
                    context.validate()?;
                }
                if let Some(formula) = formula {
                    validate_formula(formula)?;
                }
                if let Some(indentation) = indentation {
                    validate_indentation(*indentation)?;
                }
                if let Some(selection) = selection {
                    selection.validate()?;
                }
                Ok(())
            }
            Self::Paste {
                source, selection, ..
            } => {
                source.validate()?;
                selection.validate()
            }
            Self::Compute { request, .. } => request.validate(),
            Self::Action {
                source,
                formula,
                indentation,
                selection,
                formatted,
                output,
                ..
            } => {
                source.validate()?;
                validate_formula(formula)?;
                validate_indentation(*indentation)?;
                selection.validate()?;
                if let Some(formatted) = formatted {
                    formatted.validate()?;
                }
                if let Some(output) = output {
                    output.validate()?;
                }
                Ok(())
            }
            Self::Dispose {} => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "web-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "response",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum NativeResponse {
    Resolve {
        request_id: String,
        result: Vec<NativeDerivedContext>,
    },
    Open {
        request_id: String,
        result: NativeDocument,
    },
    ContextChanged {
        request_id: String,
        result: NativeDocument,
    },
    Paste {
        request_id: String,
        result: NativePasteReply,
    },
    Compute {
        request_id: String,
        result: NativeComputeReply,
    },
    Action {
        request_id: String,
        result: NativeActionResult,
    },
    Command {
        request_id: String,
        result: NativeCommandResult,
    },
}

impl NativeResponse {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Resolve { result, .. } => {
                if result.len() > MAX_RESOLVER_RESULTS {
                    return Err("resolver returned more than 16 contexts");
                }
                for context in result {
                    context.validate()?;
                }
                Ok(())
            }
            Self::Open { result, .. } | Self::ContextChanged { result, .. } => result.validate(),
            Self::Paste { result, .. } => result.validate(),
            Self::Compute { result, .. } => result.validate(),
            Self::Action { result, .. } => {
                if let Some(copied) = &result.copied {
                    copied.validate()?;
                }
                Ok(())
            }
            Self::Command { result, .. } => {
                if let Some(copied) = &result.copied {
                    copied.validate()?;
                }
                Ok(())
            }
        }
    }

    pub fn validate_for_plugin(&self, plugin_id: &str) -> Result<(), &'static str> {
        self.validate()?;
        if let Self::Resolve { result, .. } = self {
            for context in result {
                context.validate_for_plugin(plugin_id)?;
            }
        }
        Ok(())
    }
}

fn valid_plugin_type_tail(value: &str) -> bool {
    let mut segments = value.split('.');
    let mut count = 0;
    for segment in &mut segments {
        if !valid_segment(segment) {
            return false;
        }
        count += 1;
    }
    count >= 3
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn validate_formula(value: &str) -> Result<(), &'static str> {
    if value.encode_utf16().count() > MAX_FORMULA_UTF16 {
        return Err("formula exceeds 1024 UTF-16 units");
    }
    Ok(())
}

fn deserialize_formula<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    validate_formula(&value).map_err(serde::de::Error::custom)?;
    Ok(value)
}

fn deserialize_optional_formula<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    if let Some(formula) = &value {
        validate_formula(formula).map_err(serde::de::Error::custom)?;
    }
    Ok(value)
}

fn validate_indentation(value: u8) -> Result<(), &'static str> {
    if !matches!(value, 2 | 4) {
        return Err("indentation must be 2 or 4 spaces");
    }
    Ok(())
}

fn deserialize_indentation<'de, D>(deserializer: D) -> Result<u8, D::Error>
where
    D: Deserializer<'de>,
{
    let value = u8::deserialize(deserializer)?;
    validate_indentation(value).map_err(serde::de::Error::custom)?;
    Ok(value)
}

fn deserialize_optional_indentation<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<u8>::deserialize(deserializer)?;
    if let Some(indentation) = value {
        validate_indentation(indentation).map_err(serde::de::Error::custom)?;
    }
    Ok(value)
}

fn deserialize_optional_count<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<u32>::deserialize(deserializer)?;
    if value.is_some_and(|count| count as usize > MAX_RESULT_COUNT) {
        return Err(serde::de::Error::custom(
            "result count must not exceed 50000",
        ));
    }
    Ok(value)
}

fn validate_highlight_spans(spans: &[NativeHighlightSpan]) -> Result<(), &'static str> {
    if spans.len() > MAX_HIGHLIGHT_SPANS {
        return Err("highlight spans exceed 4096");
    }
    let mut previous_end = 0;
    for span in spans {
        span.validate()?;
        if span.start < previous_end {
            return Err("highlight spans must be ordered and non-overlapping");
        }
        previous_end = span.end;
    }
    Ok(())
}

fn deserialize_highlight_spans<'de, D>(
    deserializer: D,
) -> Result<Vec<NativeHighlightSpan>, D::Error>
where
    D: Deserializer<'de>,
{
    let spans = Vec::<NativeHighlightSpan>::deserialize(deserializer)?;
    validate_highlight_spans(&spans).map_err(serde::de::Error::custom)?;
    Ok(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn handle(id: &str, bytes: u32) -> TextHandle {
        TextHandle {
            id: id.into(),
            generation: 7,
            bytes,
        }
    }

    fn request(formula: &str) -> NativeComputeRequest {
        NativeComputeRequest {
            source: handle("source", 3),
            mode: "javascript".into(),
            formula: formula.into(),
            indentation: 2,
            selection: NativeSelection {
                start: 0,
                end: 0,
                direction: NativeSelectionDirection::None,
            },
            source_formatted: false,
        }
    }

    #[test]
    fn text_handle_serializes_as_an_opaque_reference_and_enforces_byte_limit() {
        let at_limit = handle("source", MAX_TEXT_BYTES as u32);
        let encoded = serde_json::to_value(&at_limit).unwrap();
        assert_eq!(
            encoded,
            json!({"id": "source", "generation": 7, "bytes": 1048576})
        );
        assert_eq!(
            serde_json::from_value::<TextHandle>(encoded).unwrap(),
            at_limit
        );

        let over = json!({"id": "source", "generation": 7, "bytes": MAX_TEXT_BYTES as u32 + 1});
        assert!(serde_json::from_value::<TextHandle>(over).is_err());
        assert!(handle("", 0).validate().is_err());
        assert!(serde_json::from_value::<TextHandle>(
            json!({"id": "source", "generation": 7, "bytes": 0, "text": "body"})
        )
        .is_err());
    }

    #[test]
    fn compute_messages_reference_text_only_through_handles() {
        let event = NativeEvent::Compute {
            request_id: "r1".into(),
            request: request("this"),
        };
        let encoded = serde_json::to_value(&event).unwrap();
        assert_eq!(
            encoded,
            json!({
                "event": "compute",
                "requestId": "r1",
                "request": {
                    "source": {"id": "source", "generation": 7, "bytes": 3},
                    "mode": "javascript",
                    "formula": "this",
                    "indentation": 2,
                    "selection": {"start": 0, "end": 0, "direction": "none"}
                }
            })
        );
        let decoded: NativeEvent = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, event);
        decoded.validate().unwrap();

        let response = NativeResponse::Compute {
            request_id: "r1".into(),
            result: NativeComputeReply {
                blocks: Vec::new(),
                formatted: Some(handle("formatted", 10)),
                selection: None,
                output: Some(handle("output", 5)),
                count: Some(2),
                spans: vec![NativeHighlightSpan {
                    start: 0,
                    end: 5,
                    kind: NativeTokenKind::Key,
                }],
                output_spans: Vec::new(),
                diagnostics: vec![NativeDiagnostic {
                    target: NativeDiagnosticTarget::Formula,
                    code: "syntax".into(),
                    message: "expected expression".into(),
                    line: Some(1),
                    column: Some(4),
                }],
            },
        };
        response.validate().unwrap();
        let encoded = serde_json::to_value(&response).unwrap();
        assert_eq!(
            encoded["result"]["formatted"],
            json!({"id": "formatted", "generation": 7, "bytes": 10})
        );
        assert_eq!(
            encoded["result"]["output"],
            json!({"id": "output", "generation": 7, "bytes": 5})
        );
        assert_eq!(
            serde_json::from_value::<NativeResponse>(encoded).unwrap(),
            response
        );
    }

    #[test]
    fn selection_offsets_are_utf16_ranges_and_direction_is_explicit() {
        for direction in ["forward", "backward", "none"] {
            let selection: NativeSelection = serde_json::from_value(json!({
                "start": 1,
                "end": MAX_HIGHLIGHT_UTF16,
                "direction": direction
            }))
            .unwrap();
            selection.validate().unwrap();
            assert_eq!(
                serde_json::to_value(selection).unwrap()["direction"],
                direction
            );
        }
        assert!(serde_json::from_value::<NativeSelection>(
            json!({"start": 5, "end": 4, "direction": "forward"})
        )
        .is_err());
        assert!(serde_json::from_value::<NativeSelection>(
            json!({"start": 0, "end": 1, "direction": "forward", "anchor": 1})
        )
        .is_err());
    }

    #[test]
    fn formula_limit_counts_utf16_units() {
        let ascii = "a".repeat(MAX_FORMULA_UTF16);
        serde_json::from_value::<NativeComputeRequest>(
            serde_json::to_value(request(&ascii)).unwrap(),
        )
        .unwrap();

        let emoji = "😀".repeat(MAX_FORMULA_UTF16 / 2);
        assert_eq!(emoji.encode_utf16().count(), MAX_FORMULA_UTF16);
        serde_json::from_value::<NativeComputeRequest>(
            serde_json::to_value(request(&emoji)).unwrap(),
        )
        .unwrap();

        let over = format!("{emoji}😀");
        assert_eq!(over.encode_utf16().count(), MAX_FORMULA_UTF16 + 2);
        assert!(serde_json::from_value::<NativeComputeRequest>(
            serde_json::to_value(request(&over)).unwrap()
        )
        .is_err());
    }

    #[test]
    fn indentation_accepts_only_two_or_four() {
        for valid in [2, 4] {
            let mut value = serde_json::to_value(request("")).unwrap();
            value["indentation"] = json!(valid);
            serde_json::from_value::<NativeComputeRequest>(value).unwrap();
        }
        for invalid in [0, 1, 3, 8] {
            let mut value = serde_json::to_value(request("")).unwrap();
            value["indentation"] = json!(invalid);
            assert!(serde_json::from_value::<NativeComputeRequest>(value).is_err());
        }
    }

    #[test]
    fn highlight_limits_and_order_are_enforced() {
        let spans = vec![NativeHighlightSpan {
            start: 0,
            end: MAX_HIGHLIGHT_UTF16 as u32,
            kind: NativeTokenKind::String,
        }];
        let reply = NativeComputeReply {
            blocks: Vec::new(),
            formatted: None,
            selection: None,
            output: None,
            count: Some(MAX_RESULT_COUNT as u32),
            spans,
            output_spans: Vec::new(),
            diagnostics: Vec::new(),
        };
        reply.validate().unwrap();
        serde_json::from_value::<NativeComputeReply>(serde_json::to_value(&reply).unwrap())
            .unwrap();

        let over_utf16 = NativeComputeReply {
            blocks: Vec::new(),
            spans: vec![NativeHighlightSpan {
                start: 0,
                end: MAX_HIGHLIGHT_UTF16 as u32 + 1,
                kind: NativeTokenKind::Key,
            }],
            ..reply.clone()
        };
        assert!(over_utf16.validate().is_err());
        assert!(serde_json::from_value::<NativeComputeReply>(
            serde_json::to_value(&over_utf16).unwrap()
        )
        .is_err());

        let overlapping = NativeComputeReply {
            blocks: Vec::new(),
            spans: vec![
                NativeHighlightSpan {
                    start: 1,
                    end: 3,
                    kind: NativeTokenKind::Key,
                },
                NativeHighlightSpan {
                    start: 2,
                    end: 4,
                    kind: NativeTokenKind::String,
                },
            ],
            ..reply.clone()
        };
        assert!(overlapping.validate().is_err());
        assert!(serde_json::from_value::<NativeComputeReply>(
            serde_json::to_value(&overlapping).unwrap()
        )
        .is_err());

        let too_many = NativeComputeReply {
            blocks: Vec::new(),
            spans: (0..=MAX_HIGHLIGHT_SPANS)
                .map(|index| NativeHighlightSpan {
                    start: index as u32,
                    end: index as u32,
                    kind: NativeTokenKind::Boolean,
                })
                .collect(),
            ..reply.clone()
        };
        assert!(too_many.validate().is_err());
        assert!(serde_json::from_value::<NativeComputeReply>(
            serde_json::to_value(&too_many).unwrap()
        )
        .is_err());

        let over_count = NativeComputeReply {
            blocks: Vec::new(),
            count: Some(MAX_RESULT_COUNT as u32 + 1),
            ..reply.clone()
        };
        assert!(over_count.validate().is_err());
        assert!(serde_json::from_value::<NativeComputeReply>(
            serde_json::to_value(&over_count).unwrap()
        )
        .is_err());

        let output_without_handle = NativeComputeReply {
            blocks: Vec::new(),
            output_spans: vec![NativeHighlightSpan {
                start: 0,
                end: 1,
                kind: NativeTokenKind::String,
            }],
            ..reply
        };
        assert!(output_without_handle.validate().is_err());
    }

    #[test]
    fn every_event_shape_is_tagged_and_rejects_unknown_fields() {
        let events = [
            NativeEvent::Resolve {
                request_id: "r".into(),
                resolver_id: "json-document".into(),
                input: NativeContext {
                    type_id: Some("core.text".into()),
                    value: None,
                    text: Some(handle("source", 4)),
                },
            },
            NativeEvent::Open {
                request_id: "r".into(),
                context: None,
                mode: Some("javascript".into()),
                formula: Some("this".into()),
                indentation: Some(2),
                selection: None,
            },
            NativeEvent::ContextChanged {
                request_id: "r".into(),
                context: None,
                mode: None,
                formula: None,
                indentation: Some(4),
                selection: Some(NativeSelection {
                    start: 1,
                    end: 2,
                    direction: NativeSelectionDirection::Backward,
                }),
            },
            NativeEvent::Paste {
                request_id: "r".into(),
                source: handle("source", 4),
                selection: NativeSelection {
                    start: 0,
                    end: 4,
                    direction: NativeSelectionDirection::Forward,
                },
                whole_document: true,
            },
            NativeEvent::Compute {
                request_id: "r".into(),
                request: request(""),
            },
            NativeEvent::Action {
                request_id: "r".into(),
                action_id: "format".into(),
                content_version: 9,
                source: handle("source", 4),
                mode: "javascript".into(),
                formula: "this".into(),
                indentation: 2,
                selection: NativeSelection {
                    start: 0,
                    end: 0,
                    direction: NativeSelectionDirection::None,
                },
                formatted: Some(handle("formatted", 4)),
                output: Some(handle("output", 2)),
            },
            NativeEvent::Command {
                request_id: "r".into(),
                command_id: "copy.compact".into(),
                input: NativeContext {
                    type_id: Some("plugin.dev.example.tool.json".into()),
                    value: None,
                    text: Some(handle("source", 4)),
                },
            },
            NativeEvent::Dispose {},
        ];

        let tags = [
            "resolve",
            "open",
            "contextChanged",
            "paste",
            "compute",
            "action",
            "command",
            "dispose",
        ];
        for (event, tag) in events.iter().zip(tags) {
            event.validate().unwrap();
            let mut encoded = serde_json::to_value(event).unwrap();
            assert_eq!(encoded["event"], tag);
            assert_eq!(
                serde_json::from_value::<NativeEvent>(encoded.clone()).unwrap(),
                *event
            );
            encoded["extra"] = json!(1);
            assert!(serde_json::from_value::<NativeEvent>(encoded).is_err());
        }
    }

    #[test]
    fn responses_include_open_context_changes_and_bounded_resolver_results() {
        let document = NativeDocument {
            source: Some(handle("source", 12)),
            mode: Some("javascript".into()),
            formula: Some("this".into()),
            indentation: Some(2),
        };
        for (response, tag) in [
            (
                NativeResponse::Open {
                    request_id: "open".into(),
                    result: document.clone(),
                },
                "open",
            ),
            (
                NativeResponse::ContextChanged {
                    request_id: "context".into(),
                    result: document,
                },
                "contextChanged",
            ),
        ] {
            response.validate().unwrap();
            let encoded = serde_json::to_value(&response).unwrap();
            assert_eq!(encoded["response"], tag);
            assert_eq!(
                encoded["result"]["source"],
                json!({"id": "source", "generation": 7, "bytes": 12})
            );
            assert_eq!(
                serde_json::from_value::<NativeResponse>(encoded).unwrap(),
                response
            );
        }

        let derived = |suffix: &str| NativeDerivedContext {
            type_id: format!("plugin.dev.example.native-tool.{suffix}"),
            value: json!({"value": suffix}),
        };
        let resolve = NativeResponse::Resolve {
            request_id: "resolve".into(),
            result: (0..MAX_RESOLVER_RESULTS)
                .map(|index| derived(&format!("type-{index}")))
                .collect(),
        };
        resolve.validate().unwrap();
        resolve
            .validate_for_plugin("dev.example.native-tool")
            .unwrap();
        assert!(resolve.validate_for_plugin("dev.example.other").is_err());

        let mut over = resolve.clone();
        if let NativeResponse::Resolve { result, .. } = &mut over {
            result.push(derived("too-many"));
        }
        assert!(over.validate().is_err());

        let empty = NativeResponse::Resolve {
            request_id: "resolve".into(),
            result: Vec::new(),
        };
        empty.validate().unwrap();

        for invalid_type in [
            "core.text",
            "plugin.",
            "plugin.dev..tool",
            "plugin.Dev.example.tool",
            "plugin.dev.example.",
        ] {
            let response = NativeResponse::Resolve {
                request_id: "resolve".into(),
                result: vec![NativeDerivedContext {
                    type_id: invalid_type.into(),
                    value: json!("value"),
                }],
            };
            assert!(response.validate().is_err(), "accepted {invalid_type}");
        }
    }

    #[test]
    fn optional_fields_are_omitted_on_the_wire() {
        let event = NativeEvent::Open {
            request_id: "r".into(),
            context: None,
            mode: None,
            formula: None,
            indentation: None,
            selection: None,
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({"event": "open", "requestId": "r"})
        );

        let operation: NativePasteReply =
            serde_json::from_value(json!({"consumed": false})).unwrap();
        assert_eq!(
            serde_json::to_value(operation).unwrap(),
            json!({"consumed": false})
        );
        assert!(serde_json::from_value::<NativePasteReply>(
            json!({"consumed": false, "replacement": null, "extra": true})
        )
        .is_err());

        let diagnostic = NativeDiagnostic {
            target: NativeDiagnosticTarget::General,
            code: "empty".into(),
            message: "No input".into(),
            line: None,
            column: None,
        };
        assert_eq!(
            serde_json::to_value(diagnostic).unwrap(),
            json!({"target": "general", "code": "empty", "message": "No input"})
        );

        let value: Value = serde_json::to_value(NativeDocument::default()).unwrap();
        assert_eq!(value, json!({}));
        assert_eq!(
            serde_json::from_value::<NativeDocument>(Value::Object(Default::default())).unwrap(),
            NativeDocument::default()
        );
    }

    #[test]
    fn declarative_blocks_enforce_shapes_and_limits() {
        let reply: NativeComputeReply = serde_json::from_value(json!({
            "blocks": [
                {"type": "metrics", "title": "Stats", "items": [{"label": "Words", "value": "42"}]},
                {"type": "key_value", "items": [{"label": "Format", "value": "JSON"}]},
                {"type": "table", "columns": ["Key", "Value"], "rows": [["a", "1"]]},
                {"type": "callout", "tone": "info", "message": "Ready"},
                {"type": "badges", "items": ["utf-8", "valid"]},
                {"type": "text", "title": "Note", "content": "line 1\nline 2", "monospace": true}
            ]
        }))
        .unwrap();
        assert!(reply.validate().is_ok());

        let ragged: NativeComputeReply = serde_json::from_value(json!({
            "blocks": [{"type": "table", "columns": ["A", "B"], "rows": [["only-one"]]}]
        }))
        .unwrap();
        assert!(ragged.validate().is_err());

        let empty_callout: NativeComputeReply = serde_json::from_value(json!({
            "blocks": [{"type": "callout", "tone": "warning", "message": "   "}]
        }))
        .unwrap();
        assert!(empty_callout.validate().is_err());
    }
}
