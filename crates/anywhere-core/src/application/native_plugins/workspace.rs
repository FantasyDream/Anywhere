//! Pure Rust state for one native plugin workspace. It never runs plugin code.
//!
//! The state machine owns drafts, formulas, freshness tokens and copy
//! qualification. Text returned by QuickJS is only accepted through a handle
//! owned by the current session/page/generation in [`BufferStore`].

use super::buffers::{BufferError, BufferScope, BufferStore};
use anywhere_protocol::{
    native_bridge::{
        NativeActionResult, NativeBlock, NativeComputeReply, NativeContext, NativeDiagnostic,
        NativeDiagnosticTarget, NativeDocument, NativeHighlightSpan, NativeKeyValueItem,
        NativeMetricItem, NativePasteReply, NativeSelection, NativeSelectionDirection, TextHandle,
        MAX_FORMULA_UTF16, MAX_HIGHLIGHT_SPANS, MAX_HIGHLIGHT_UTF16, MAX_TEXT_BYTES,
    },
    SessionId,
};
use std::{collections::BTreeMap, fmt};

pub const MAX_DIAGNOSTICS: usize = 32;
pub const MAX_DIAGNOSTIC_CODE_BYTES: usize = 64;
pub const MAX_DIAGNOSTIC_MESSAGE_BYTES: usize = 512;
pub const MAX_ACTION_ID_BYTES: usize = 128;
pub const DEFAULT_INDENTATION: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceModeDefinition {
    pub id: String,
    pub prefix: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceContext {
    /// Host-supplied source identity. Empty sources never replace workspace text.
    pub source: String,
    pub context: NativeContext,
    pub selection: Option<NativeSelection>,
    pub indentation: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceOpen {
    pub session_id: SessionId,
    pub plugin_id: String,
    pub digest: String,
    pub auth_generation: u64,
    pub page_id: String,
    pub modes: Vec<WorkspaceModeDefinition>,
    pub default_mode: String,
    pub formulas: BTreeMap<String, String>,
    pub indentation: u8,
    pub selection: Option<NativeSelection>,
    pub startup: Option<WorkspaceContext>,
    /// Context events that arrived while the page was opening. Only the last
    /// valid event is consulted after the startup input is applied.
    pub pending_contexts: Vec<WorkspaceContext>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceLifecycle {
    Active,
    Suspended,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentationSource {
    HostPreference,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputeTrigger {
    Automatic,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RequestVersion {
    session_id: SessionId,
    plugin_id: String,
    page_id: String,
    generation: u64,
    auth_generation: u64,
    content_version: u64,
    request_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeToken {
    version: RequestVersion,
    pub mode: String,
    pub formula: String,
    pub indentation: u8,
    pub selection: NativeSelection,
    selection_version: u64,
    pub trigger: ComputeTrigger,
}

impl ComputeToken {
    pub(crate) fn generation(&self) -> u64 {
        self.version.generation
    }

    pub(crate) fn request_seq(&self) -> u64 {
        self.version.request_seq
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteToken {
    version: RequestVersion,
}

impl PasteToken {
    pub(crate) fn generation(&self) -> u64 {
        self.version.generation
    }

    pub(crate) fn request_seq(&self) -> u64 {
        self.version.request_seq
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionToken {
    version: RequestVersion,
    pub action_id: String,
    pub action_seq: u64,
}

impl ActionToken {
    pub(crate) fn generation(&self) -> u64 {
        self.version.generation
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingClipboardWrite {
    text: String,
    handle: TextHandle,
    version: RequestVersion,
}

impl PendingClipboardWrite {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn bytes(&self) -> usize {
        self.text.len()
    }

    pub fn handle(&self) -> &TextHandle {
        &self.handle
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComputeOutcome {
    Applied { formatted: bool, has_output: bool },
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasteOutcome {
    Applied { content_version: u64 },
    Original { consumed: bool },
    Discarded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionOutcome {
    Completed {
        clipboard: Option<PendingClipboardWrite>,
        message: Option<String>,
    },
    Failed {
        message: String,
    },
    Discarded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    Inactive,
    InvalidState,
    InvalidConfig(&'static str),
    InvalidText,
    InvalidFormula,
    InvalidSelection,
    InvalidIndentation,
    InvalidMode,
    Busy,
    Composing,
    InvalidReply(&'static str),
    Buffer(BufferError),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inactive => formatter.write_str("workspace is not interactive"),
            Self::InvalidState => formatter.write_str("workspace state changed"),
            Self::InvalidConfig(message) => formatter.write_str(message),
            Self::InvalidText => formatter.write_str("text exceeds 1 MiB"),
            Self::InvalidFormula => formatter.write_str("formula exceeds 1024 UTF-16 units"),
            Self::InvalidSelection => formatter.write_str("selection is outside the text"),
            Self::InvalidIndentation => formatter.write_str("indentation must be 2 or 4"),
            Self::InvalidMode => formatter.write_str("workspace mode is unavailable"),
            Self::Busy => formatter.write_str("an explicit action is already running"),
            Self::Composing => formatter.write_str("input composition is active"),
            Self::InvalidReply(message) => formatter.write_str(message),
            Self::Buffer(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for WorkspaceError {}

impl From<BufferError> for WorkspaceError {
    fn from(error: BufferError) -> Self {
        Self::Buffer(error)
    }
}

pub struct NativeWorkspace {
    session_id: SessionId,
    plugin_id: String,
    digest: String,
    auth_generation: u64,
    page_id: String,
    generation: u64,
    content_version: u64,
    request_seq: u64,
    action_seq: u64,
    input: String,
    input_formatted: bool,
    mode: String,
    formulas: BTreeMap<String, String>,
    indentation: u8,
    indentation_source: IndentationSource,
    selection: NativeSelection,
    selection_version: u64,
    output: Option<TextHandle>,
    spans: Vec<NativeHighlightSpan>,
    output_spans: Vec<NativeHighlightSpan>,
    count: Option<u32>,
    diagnostics: Vec<NativeDiagnostic>,
    blocks: Vec<NativeBlock>,
    highlight_downgraded: bool,
    busy_action: Option<ActionToken>,
    pending_compute: Option<ComputeToken>,
    pending_paste: Option<PasteToken>,
    composing: bool,
    edited: bool,
    cleared: bool,
    user_operated: bool,
    lifecycle: WorkspaceLifecycle,
    last_context_source: Option<String>,
    last_context_text: Option<String>,
}

impl NativeWorkspace {
    pub fn open(config: WorkspaceOpen, buffers: &BufferStore) -> Result<Self, WorkspaceError> {
        validate_open(&config)?;
        let scope = BufferScope::new(config.session_id, config.page_id.clone(), 1);
        let mut formulas = BTreeMap::new();
        for mode in &config.modes {
            let formula = config.formulas.get(&mode.id).cloned().unwrap_or_default();
            if utf16_len(&formula) > MAX_FORMULA_UTF16 {
                return Err(WorkspaceError::InvalidFormula);
            }
            formulas.insert(mode.id.clone(), formula);
        }

        let mut workspace = Self {
            session_id: config.session_id,
            plugin_id: config.plugin_id,
            digest: config.digest,
            auth_generation: config.auth_generation,
            page_id: config.page_id,
            generation: 1,
            content_version: 0,
            request_seq: 0,
            action_seq: 0,
            input: String::new(),
            input_formatted: false,
            mode: config.default_mode.clone(),
            formulas,
            indentation: config.indentation,
            indentation_source: IndentationSource::HostPreference,
            selection: caret_selection(0),
            selection_version: 0,
            output: None,
            spans: Vec::new(),
            output_spans: Vec::new(),
            count: None,
            diagnostics: Vec::new(),
            blocks: Vec::new(),
            highlight_downgraded: false,
            busy_action: None,
            pending_compute: None,
            pending_paste: None,
            composing: false,
            edited: false,
            cleared: false,
            user_operated: false,
            lifecycle: WorkspaceLifecycle::Active,
            last_context_source: None,
            last_context_text: None,
        };

        if let Some(startup) = &config.startup {
            if let Some(text) = read_context_text(&scope, startup, buffers)? {
                workspace.apply_startup_context(startup, text, config.selection)?;
            } else if let Some(selection) = config.selection {
                validate_selection(&workspace.input, &selection)?;
                workspace.selection = selection;
            }
        } else if let Some(selection) = config.selection {
            validate_selection(&workspace.input, &selection)?;
            workspace.selection = selection;
        }

        if let Some(pending) = config
            .pending_contexts
            .iter()
            .rev()
            .find(|context| !context.source.trim().is_empty() && context.context.text.is_some())
        {
            workspace.apply_context(pending, buffers)?;
        }
        Ok(workspace)
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn auth_generation(&self) -> u64 {
        self.auth_generation
    }

    pub fn page_id(&self) -> &str {
        &self.page_id
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn content_version(&self) -> u64 {
        self.content_version
    }

    pub fn request_seq(&self) -> u64 {
        self.request_seq
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn input_formatted(&self) -> bool {
        self.input_formatted
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn formula(&self) -> &str {
        self.formulas
            .get(&self.mode)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn formulas(&self) -> &BTreeMap<String, String> {
        &self.formulas
    }

    pub fn indentation(&self) -> u8 {
        self.indentation
    }

    pub fn indentation_source(&self) -> IndentationSource {
        self.indentation_source
    }

    pub fn selection(&self) -> &NativeSelection {
        &self.selection
    }

    pub fn output(&self) -> Option<&TextHandle> {
        self.output.as_ref()
    }

    pub fn spans(&self) -> &[NativeHighlightSpan] {
        &self.spans
    }

    pub fn output_spans(&self) -> &[NativeHighlightSpan] {
        &self.output_spans
    }

    pub fn count(&self) -> Option<u32> {
        self.count
    }

    pub fn diagnostics(&self) -> &[NativeDiagnostic] {
        &self.diagnostics
    }

    pub fn blocks(&self) -> &[NativeBlock] {
        &self.blocks
    }

    pub fn highlight_downgraded(&self) -> bool {
        self.highlight_downgraded
    }

    pub fn busy_action_id(&self) -> Option<&str> {
        self.busy_action
            .as_ref()
            .map(|action| action.action_id.as_str())
    }

    pub fn composing(&self) -> bool {
        self.composing
    }

    pub fn edited(&self) -> bool {
        self.edited
    }

    pub fn cleared(&self) -> bool {
        self.cleared
    }

    pub fn lifecycle(&self) -> WorkspaceLifecycle {
        self.lifecycle
    }

    pub fn is_active(&self) -> bool {
        self.lifecycle == WorkspaceLifecycle::Active
    }

    pub fn scope(&self) -> BufferScope {
        BufferScope::new(self.session_id, self.page_id.clone(), self.generation)
    }

    /// Apply the document returned by the initial `Open` dispatch before any
    /// user edit or operation. It may normalize startup input, mode or formula
    /// without marking the workspace as user-edited.
    pub fn apply_open_document(
        &mut self,
        document: NativeDocument,
        buffers: &BufferStore,
    ) -> Result<bool, WorkspaceError> {
        self.require_active()?;
        document.validate().map_err(WorkspaceError::InvalidReply)?;

        let scope = self.scope();
        let source = document
            .source
            .as_ref()
            .map(|handle| {
                buffers
                    .get(&scope, handle)
                    .map(str::to_owned)
                    .map_err(WorkspaceError::from)
            })
            .transpose()?;
        if let Some(source) = &source {
            validate_text(source)?;
        }

        let mode = document.mode.clone().unwrap_or_else(|| self.mode.clone());
        if !self.formulas.contains_key(&mode) {
            return Err(WorkspaceError::InvalidMode);
        }
        if let Some(formula) = &document.formula {
            validate_formula(formula)?;
        }
        if let Some(indentation) = document.indentation {
            validate_indentation(indentation)?;
        }

        let mode_changed = self.mode != mode;
        let formula_changed = document
            .formula
            .as_ref()
            .is_some_and(|formula| self.formulas.get(&mode).map(String::as_str) != Some(formula));
        let indentation_changed = document.indentation.is_some_and(|indentation| {
            self.indentation_source != IndentationSource::User && self.indentation != indentation
        });
        let source_changed = source
            .as_ref()
            .is_some_and(|source| source.as_str() != self.input);
        let changed = mode_changed || formula_changed || indentation_changed || source_changed;
        if !changed {
            return Ok(false);
        }

        if let Some(source) = source {
            self.input = source;
            self.selection = clamp_selection(&self.input, &self.selection);
            self.selection_version = self.selection_version.saturating_add(1);
            self.content_version = self.content_version.saturating_add(1);
        }
        if mode_changed {
            self.mode = mode.to_owned();
        }
        if let Some(formula) = document.formula {
            self.formulas.insert(mode, formula);
        }
        if indentation_changed {
            if let Some(indentation) = document.indentation {
                self.indentation = indentation;
                self.indentation_source = IndentationSource::HostPreference;
            }
        }
        self.input_formatted = false;
        self.clear_result_and_invalidate();
        Ok(true)
    }

    pub fn can_write_clipboard(&self, pending: &PendingClipboardWrite) -> bool {
        self.request_is_current(&pending.version) && !self.cleared
    }

    pub fn apply_indentation_preference(&mut self, value: u8) -> Result<bool, WorkspaceError> {
        validate_indentation(value)?;
        if self.lifecycle != WorkspaceLifecycle::Active
            || self.indentation_source == IndentationSource::User
            || self.indentation == value
        {
            return Ok(false);
        }
        self.indentation = value;
        self.indentation_source = IndentationSource::HostPreference;
        self.input_formatted = false;
        if self.is_active() {
            self.clear_result_and_invalidate();
        }
        Ok(true)
    }

    pub fn set_indentation(&mut self, value: u8) -> Result<(), WorkspaceError> {
        self.require_active()?;
        validate_indentation(value)?;
        self.user_operated = true;
        self.indentation_source = IndentationSource::User;
        if self.indentation == value {
            return Ok(());
        }
        self.indentation = value;
        self.input_formatted = false;
        self.clear_result_and_invalidate();
        Ok(())
    }

    pub fn context_changed(
        &mut self,
        update: &WorkspaceContext,
        buffers: &BufferStore,
    ) -> Result<bool, WorkspaceError> {
        if self.lifecycle != WorkspaceLifecycle::Active
            || self.edited
            || self.cleared
            || self.user_operated
            || self.busy_action.is_some()
            || self.composing
        {
            return Ok(false);
        }
        if update.source.trim().is_empty() || update.context.text.is_none() {
            return Ok(false);
        }
        if self.last_context_source.as_deref() == Some(update.source.as_str()) {
            if let Some(previous) = &self.last_context_text {
                let scope = self.scope();
                let Some(handle) = update.context.text.as_ref() else {
                    return Ok(false);
                };
                if buffers.get(&scope, handle)? == previous {
                    return Ok(false);
                }
            }
        }
        self.apply_context(update, buffers)
    }

    pub fn finish_compute(&mut self, token: &ComputeToken) {
        self.pending_compute.take_if(|pending| pending == token);
    }

    fn apply_context(
        &mut self,
        update: &WorkspaceContext,
        buffers: &BufferStore,
    ) -> Result<bool, WorkspaceError> {
        if update.source.trim().is_empty() {
            return Ok(false);
        }
        if let Some(indentation) = update.indentation {
            validate_indentation(indentation)?;
        }
        let scope = self.scope();
        let text = read_context_text(&scope, update, buffers)?;
        let Some(text) = text else {
            return Ok(false);
        };
        if self.last_context_source.as_deref() == Some(update.source.as_str())
            && self.last_context_text.as_deref() == Some(text.as_str())
        {
            return Ok(false);
        }
        let selection = update.selection.unwrap_or_else(|| caret_selection(0));
        validate_selection(&text, &selection)?;

        self.input = text;
        self.selection = selection;
        self.selection_version = self.selection_version.saturating_add(1);
        self.content_version = self.content_version.saturating_add(1);
        self.edited = false;
        self.cleared = false;
        self.input_formatted = false;
        self.last_context_source = Some(update.source.clone());
        self.last_context_text = Some(self.input.clone());
        if let Some(indentation) = update.indentation {
            if self.indentation_source != IndentationSource::User {
                self.indentation = indentation;
                self.indentation_source = IndentationSource::HostPreference;
            }
        }
        self.clear_result_and_invalidate();
        Ok(true)
    }

    pub fn user_edit(
        &mut self,
        text: impl Into<String>,
        selection: NativeSelection,
    ) -> Result<(), WorkspaceError> {
        self.require_active()?;
        let text = text.into();
        validate_text(&text)?;
        validate_selection(&text, &selection)?;
        self.replace_input(text, selection);
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), WorkspaceError> {
        self.user_edit(String::new(), caret_selection(0))
    }

    pub fn set_mode(&mut self, mode: &str) -> Result<(), WorkspaceError> {
        self.require_active()?;
        if !self.formulas.contains_key(mode) {
            return Err(WorkspaceError::InvalidMode);
        }
        if self.mode == mode {
            return Ok(());
        }
        self.mode = mode.to_owned();
        self.user_operated = true;
        self.clear_result_and_invalidate();
        Ok(())
    }

    pub fn set_formula(&mut self, formula: impl Into<String>) -> Result<(), WorkspaceError> {
        self.require_active()?;
        let formula = formula.into();
        validate_formula(&formula)?;
        let current = self.formulas.get(&self.mode).cloned().unwrap_or_default();
        if current == formula {
            return Ok(());
        }
        self.formulas.insert(self.mode.clone(), formula);
        self.user_operated = true;
        self.clear_result_and_invalidate();
        Ok(())
    }

    pub fn set_composing(&mut self, composing: bool) -> Result<(), WorkspaceError> {
        self.require_active()?;
        self.composing = composing;
        if composing {
            self.invalidate_requests();
        }
        Ok(())
    }

    pub fn schedule_compute(&mut self) -> Result<ComputeToken, WorkspaceError> {
        self.begin_compute(ComputeTrigger::Automatic)
    }

    pub fn run_compute(&mut self) -> Result<ComputeToken, WorkspaceError> {
        self.begin_compute(ComputeTrigger::Manual)
    }

    fn begin_compute(&mut self, trigger: ComputeTrigger) -> Result<ComputeToken, WorkspaceError> {
        self.require_active()?;
        if self.composing {
            return Err(WorkspaceError::Composing);
        }
        if self.busy_action.is_some() {
            return Err(WorkspaceError::Busy);
        }
        if trigger == ComputeTrigger::Manual {
            self.user_operated = true;
        }
        let version = self.next_request_version();
        self.pending_paste = None;
        let token = ComputeToken {
            version,
            mode: self.mode.clone(),
            formula: self.formula().to_owned(),
            indentation: self.indentation,
            selection: self.selection,
            selection_version: self.selection_version,
            trigger,
        };
        self.pending_compute = Some(token.clone());
        self.clear_result_fields();
        Ok(token)
    }

    pub fn compute_token_is_current(&self, token: &ComputeToken) -> bool {
        self.request_is_current(&token.version)
            && self.pending_compute.as_ref() == Some(token)
            && token.mode == self.mode
            && token.formula == self.formula()
            && token.indentation == self.indentation
    }

    pub fn apply_compute(
        &mut self,
        token: &ComputeToken,
        reply: NativeComputeReply,
        buffers: &BufferStore,
    ) -> Result<ComputeOutcome, WorkspaceError> {
        if !self.compute_token_is_current(token) {
            return Ok(ComputeOutcome::Stale);
        }

        // A current response consumes the token even if validation fails.
        self.finish_compute(token);
        reply.validate().map_err(WorkspaceError::InvalidReply)?;
        validate_diagnostics(&reply.diagnostics)?;
        let scope = self.scope();
        let formatted = reply
            .formatted
            .as_ref()
            .map(|handle| buffers.get(&scope, handle))
            .transpose()?;
        let output_text = reply
            .output
            .as_ref()
            .map(|handle| buffers.get(&scope, handle))
            .transpose()?;
        let next_input = formatted.unwrap_or(&self.input);
        let selection = match reply.selection {
            Some(selection) => {
                validate_selection(next_input, &selection)?;
                Some(selection)
            }
            None if formatted.is_some() => Some(clamp_selection(next_input, &self.selection)),
            None => None,
        };
        validate_spans(next_input, &reply.spans)?;
        let downgraded = utf16_exceeds(next_input, MAX_HIGHLIGHT_UTF16);
        let output_spans = match output_text {
            Some(text) => {
                validate_spans(text, &reply.output_spans)?;
                if utf16_exceeds(text, MAX_HIGHLIGHT_UTF16) {
                    Vec::new()
                } else {
                    reply.output_spans
                }
            }
            None if reply.output_spans.is_empty() => Vec::new(),
            None => {
                return Err(WorkspaceError::InvalidReply(
                    "output highlight spans require an output handle",
                ))
            }
        };

        let formatted_applied = formatted.is_some();
        let input_valid = reply
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.target != NativeDiagnosticTarget::Input);
        if let Some(formatted) = formatted {
            self.input = formatted.to_owned();
            self.content_version = self.content_version.saturating_add(1);
            self.input_formatted = true;
        } else {
            self.input_formatted = input_valid;
        }
        if let Some(selection) = selection {
            if formatted_applied || self.selection_version == token.selection_version {
                self.selection = selection;
                self.selection_version = self.selection_version.saturating_add(1);
            }
        }
        self.output = reply.output;
        self.spans = if downgraded { Vec::new() } else { reply.spans };
        self.output_spans = output_spans;
        self.count = reply.count;
        self.diagnostics = reply.diagnostics;
        self.blocks = sanitize_blocks(reply.blocks);
        self.highlight_downgraded = downgraded;
        Ok(ComputeOutcome::Applied {
            formatted: formatted_applied,
            has_output: self.output.is_some(),
        })
    }

    pub fn begin_paste(
        &mut self,
        whole_document: bool,
    ) -> Result<Option<PasteToken>, WorkspaceError> {
        if !whole_document {
            return Ok(None);
        }
        self.require_active()?;
        if self.composing {
            return Err(WorkspaceError::Composing);
        }
        self.user_operated = true;
        self.clear_result_and_invalidate();
        Ok(Some(self.start_paste()))
    }

    pub fn begin_user_paste(
        &mut self,
        text: impl Into<String>,
        selection: NativeSelection,
        whole_document: bool,
    ) -> Result<Option<PasteToken>, WorkspaceError> {
        self.require_active()?;
        if whole_document && self.composing {
            return Err(WorkspaceError::Composing);
        }
        let text = text.into();
        validate_text(&text)?;
        validate_selection(&text, &selection)?;
        self.replace_input(text, selection);
        Ok(whole_document.then(|| self.start_paste()))
    }

    fn start_paste(&mut self) -> PasteToken {
        let token = PasteToken {
            version: self.next_request_version(),
        };
        self.pending_paste = Some(token.clone());
        token
    }

    pub fn paste_token_is_current(&self, token: &PasteToken) -> bool {
        self.request_is_current(&token.version) && self.pending_paste.as_ref() == Some(token)
    }

    pub fn cancel_paste_if_current(&mut self, token: &PasteToken) -> bool {
        let current = self
            .pending_paste
            .take_if(|pending| pending == token)
            .is_some()
            && self.request_is_current(&token.version);
        if current {
            self.request_seq = self.request_seq.saturating_add(1);
        }
        current
    }

    pub fn apply_paste(
        &mut self,
        token: &PasteToken,
        reply: NativePasteReply,
        buffers: &BufferStore,
    ) -> Result<PasteOutcome, WorkspaceError> {
        if !self.paste_token_is_current(token) {
            self.pending_paste.take_if(|pending| pending == token);
            return Ok(PasteOutcome::Discarded);
        }
        reply.validate().map_err(WorkspaceError::InvalidReply)?;
        let Some(replacement) = reply.replacement.filter(|_| reply.consumed) else {
            self.pending_paste = None;
            return Ok(PasteOutcome::Original {
                consumed: reply.consumed,
            });
        };
        let scope = self.scope();
        let text = buffers.get(&scope, &replacement)?.to_owned();
        validate_text(&text)?;
        let end = utf16_len(&text) as u32;
        self.replace_input(text, caret_selection(end));
        Ok(PasteOutcome::Applied {
            content_version: self.content_version,
        })
    }

    pub fn begin_action(&mut self, action_id: &str) -> Result<ActionToken, WorkspaceError> {
        self.require_active()?;
        if self.composing {
            return Err(WorkspaceError::Composing);
        }
        if !valid_action_id(action_id) {
            return Err(WorkspaceError::InvalidConfig("invalid action identifier"));
        }
        if self.busy_action.is_some() {
            return Err(WorkspaceError::Busy);
        }
        let version = self.next_request_version();
        self.pending_compute = None;
        self.pending_paste = None;
        self.action_seq = self.action_seq.saturating_add(1);
        let token = ActionToken {
            version,
            action_id: action_id.to_owned(),
            action_seq: self.action_seq,
        };
        self.busy_action = Some(token.clone());
        self.user_operated = true;
        Ok(token)
    }

    pub fn cancel_action_if_current(&mut self, token: &ActionToken) -> bool {
        self.busy_action
            .take_if(|pending| pending == token)
            .is_some()
            && self.request_is_current(&token.version)
    }

    pub fn action_token_is_current(&self, token: &ActionToken) -> bool {
        self.request_is_current(&token.version) && self.busy_action.as_ref() == Some(token)
    }

    pub fn apply_action(
        &mut self,
        token: &ActionToken,
        result: Result<NativeActionResult, String>,
        buffers: &BufferStore,
    ) -> Result<ActionOutcome, WorkspaceError> {
        if !self.cancel_action_if_current(token) {
            return Ok(ActionOutcome::Discarded);
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(message) => {
                return Ok(ActionOutcome::Failed {
                    message: normalize_message(&message),
                })
            }
        };
        let message = reply.message.as_deref().map(normalize_message);
        let clipboard = if let Some(handle) = reply.copied {
            handle.validate().map_err(WorkspaceError::InvalidReply)?;
            Some(PendingClipboardWrite {
                text: buffers.get(&self.scope(), &handle)?.to_owned(),
                handle,
                version: token.version.clone(),
            })
        } else {
            None
        };
        Ok(ActionOutcome::Completed { clipboard, message })
    }

    pub fn suspend(&mut self) {
        if self.lifecycle != WorkspaceLifecycle::Active {
            return;
        }
        self.lifecycle = WorkspaceLifecycle::Suspended;
        self.auth_generation = 0;
        self.composing = false;
        self.clear_result_and_invalidate();
    }

    pub fn restore(
        &mut self,
        buffers: &mut BufferStore,
        auth_generation: u64,
    ) -> Result<BufferScope, WorkspaceError> {
        if self.lifecycle != WorkspaceLifecycle::Suspended {
            return Err(WorkspaceError::InvalidState);
        }
        if auth_generation == 0 {
            return Err(WorkspaceError::InvalidConfig(
                "authorization generation must be nonzero",
            ));
        }
        let previous_scope = self.scope();
        buffers.drop_scope(&previous_scope);
        self.generation = self.generation.saturating_add(1);
        self.auth_generation = auth_generation;
        self.lifecycle = WorkspaceLifecycle::Active;
        self.composing = false;
        self.clear_result_and_invalidate();
        Ok(self.scope())
    }

    pub fn expire(&mut self, buffers: &mut BufferStore) -> usize {
        let dropped = if self.lifecycle == WorkspaceLifecycle::Expired {
            0
        } else {
            buffers.drop_scope(&self.scope())
        };
        self.lifecycle = WorkspaceLifecycle::Expired;
        self.auth_generation = 0;
        self.composing = false;
        self.input.clear();
        self.input_formatted = false;
        for formula in self.formulas.values_mut() {
            formula.clear();
        }
        self.selection = caret_selection(0);
        self.selection_version = self.selection_version.saturating_add(1);
        self.clear_result_fields();
        self.edited = false;
        self.cleared = false;
        self.user_operated = false;
        self.invalidate_requests();
        self.generation = self.generation.saturating_add(1);
        dropped
    }

    fn apply_startup_context(
        &mut self,
        startup: &WorkspaceContext,
        text: String,
        initial_selection: Option<NativeSelection>,
    ) -> Result<(), WorkspaceError> {
        validate_text(&text)?;
        if let Some(indentation) = startup.indentation {
            validate_indentation(indentation)?;
        }
        let selection = startup
            .selection
            .or(initial_selection)
            .unwrap_or_else(|| caret_selection(0));
        validate_selection(&text, &selection)?;
        self.input = text;
        self.selection = selection;
        self.selection_version = self.selection_version.saturating_add(1);
        self.content_version = 1;
        self.cleared = false;
        if !startup.source.trim().is_empty() {
            self.last_context_source = Some(startup.source.clone());
            self.last_context_text = Some(self.input.clone());
        }
        if let Some(indentation) = startup.indentation {
            self.indentation = indentation;
            self.indentation_source = IndentationSource::HostPreference;
        }
        Ok(())
    }

    fn next_request_version(&mut self) -> RequestVersion {
        self.request_seq = self.request_seq.saturating_add(1);
        RequestVersion {
            session_id: self.session_id,
            plugin_id: self.plugin_id.clone(),
            page_id: self.page_id.clone(),
            generation: self.generation,
            auth_generation: self.auth_generation,
            content_version: self.content_version,
            request_seq: self.request_seq,
        }
    }

    fn request_is_current(&self, version: &RequestVersion) -> bool {
        self.lifecycle == WorkspaceLifecycle::Active
            && self.auth_generation != 0
            && version.session_id == self.session_id
            && version.plugin_id == self.plugin_id
            && version.page_id == self.page_id
            && version.generation == self.generation
            && version.auth_generation == self.auth_generation
            && version.content_version == self.content_version
            && version.request_seq == self.request_seq
    }

    fn require_active(&self) -> Result<(), WorkspaceError> {
        if self.lifecycle == WorkspaceLifecycle::Active {
            Ok(())
        } else {
            Err(WorkspaceError::Inactive)
        }
    }

    fn replace_input(&mut self, text: String, selection: NativeSelection) {
        self.input = text;
        self.selection = selection;
        self.selection_version = self.selection_version.saturating_add(1);
        self.content_version = self.content_version.saturating_add(1);
        self.edited = true;
        self.cleared = self.input.is_empty();
        self.user_operated = true;
        self.input_formatted = false;
        self.clear_result_and_invalidate();
    }

    fn clear_result_fields(&mut self) {
        self.output = None;
        self.spans.clear();
        self.output_spans.clear();
        self.count = None;
        self.diagnostics.clear();
        self.blocks.clear();
        self.highlight_downgraded = false;
    }

    fn invalidate_requests(&mut self) {
        self.pending_compute = None;
        self.pending_paste = None;
        self.busy_action = None;
        self.request_seq = self.request_seq.saturating_add(1);
    }

    fn clear_result_and_invalidate(&mut self) {
        self.invalidate_requests();
        self.clear_result_fields();
    }
}

fn validate_open(config: &WorkspaceOpen) -> Result<(), WorkspaceError> {
    if config.session_id == 0 {
        return Err(WorkspaceError::InvalidConfig("session id must be nonzero"));
    }
    if config.plugin_id.trim().is_empty()
        || config.plugin_id.len() > 256
        || config.digest.trim().is_empty()
        || config.digest.len() > 256
        || config.page_id.trim().is_empty()
        || config.page_id.len() > 128
        || config.auth_generation == 0
    {
        return Err(WorkspaceError::InvalidConfig(
            "workspace identity or authorization is invalid",
        ));
    }
    if config.modes.is_empty() || config.modes.len() > 16 {
        return Err(WorkspaceError::InvalidConfig(
            "workspace requires one to sixteen modes",
        ));
    }
    let mut modes = std::collections::BTreeSet::new();
    for mode in &config.modes {
        if mode.id.trim().is_empty()
            || mode.id.len() > 64
            || !modes.insert(mode.id.as_str())
            || mode.prefix.len() > 64
        {
            return Err(WorkspaceError::InvalidConfig(
                "workspace mode definition is invalid",
            ));
        }
    }
    if !modes.contains(config.default_mode.as_str()) {
        return Err(WorkspaceError::InvalidConfig(
            "default workspace mode is unavailable",
        ));
    }
    for (mode, formula) in &config.formulas {
        if !modes.contains(mode.as_str()) {
            return Err(WorkspaceError::InvalidConfig(
                "formula names an unavailable mode",
            ));
        }
        validate_formula(formula)?;
    }
    validate_indentation(config.indentation)?;
    Ok(())
}

fn read_context_text(
    scope: &BufferScope,
    update: &WorkspaceContext,
    buffers: &BufferStore,
) -> Result<Option<String>, WorkspaceError> {
    Ok(update
        .context
        .text
        .as_ref()
        .map(|handle| buffers.get(scope, handle).map(str::to_owned))
        .transpose()?)
}

fn validate_text(text: &str) -> Result<(), WorkspaceError> {
    if text.len() > MAX_TEXT_BYTES {
        Err(WorkspaceError::InvalidText)
    } else {
        Ok(())
    }
}

fn validate_formula(formula: &str) -> Result<(), WorkspaceError> {
    if utf16_len(formula) > MAX_FORMULA_UTF16 {
        Err(WorkspaceError::InvalidFormula)
    } else {
        Ok(())
    }
}

fn validate_indentation(value: u8) -> Result<(), WorkspaceError> {
    if matches!(value, 2 | 4) {
        Ok(())
    } else {
        Err(WorkspaceError::InvalidIndentation)
    }
}

fn valid_action_id(action_id: &str) -> bool {
    !action_id.is_empty()
        && action_id.len() <= MAX_ACTION_ID_BYTES
        && action_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn utf16_exceeds(text: &str, limit: usize) -> bool {
    let mut units = 0usize;
    for ch in text.chars() {
        units += ch.len_utf16();
        if units > limit {
            return true;
        }
    }
    false
}

struct Utf16Cursor<'a> {
    chars: std::str::Chars<'a>,
    units: usize,
}

impl<'a> Utf16Cursor<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.chars(),
            units: 0,
        }
    }

    fn advance_to(&mut self, target: usize) -> bool {
        while self.units < target {
            let Some(ch) = self.chars.next() else {
                return false;
            };
            self.units += ch.len_utf16();
            if self.units > target {
                return false;
            }
        }
        self.units == target
    }
}

fn is_utf16_boundary(text: &str, offset: usize) -> bool {
    Utf16Cursor::new(text).advance_to(offset)
}

fn validate_selection(text: &str, selection: &NativeSelection) -> Result<(), WorkspaceError> {
    selection
        .validate()
        .map_err(|_| WorkspaceError::InvalidSelection)?;
    let start = selection.start as usize;
    let end = selection.end as usize;
    if start > end {
        return Err(WorkspaceError::InvalidSelection);
    }
    let mut cursor = Utf16Cursor::new(text);
    if !cursor.advance_to(start) || !cursor.advance_to(end) {
        return Err(WorkspaceError::InvalidSelection);
    }
    Ok(())
}

fn clamp_selection(text: &str, selection: &NativeSelection) -> NativeSelection {
    let len = utf16_len(text);
    let clamp = |offset: u32| {
        let offset = (offset as usize).min(len);
        if is_utf16_boundary(text, offset) {
            offset as u32
        } else {
            let mut units = 0usize;
            for ch in text.chars() {
                let next = units + ch.len_utf16();
                if next > offset {
                    break;
                }
                units = next;
            }
            units as u32
        }
    };
    let mut start = clamp(selection.start);
    let mut end = clamp(selection.end);
    if start > end {
        std::mem::swap(&mut start, &mut end);
    }
    NativeSelection {
        start,
        end,
        direction: selection.direction,
    }
}

fn validate_spans(text: &str, spans: &[NativeHighlightSpan]) -> Result<(), WorkspaceError> {
    if spans.len() > MAX_HIGHLIGHT_SPANS {
        return Err(WorkspaceError::InvalidReply("highlight spans exceed 4096"));
    }
    if spans.is_empty() {
        return Ok(());
    }
    let mut previous_end = 0u32;
    let mut cursor = Utf16Cursor::new(text);
    for span in spans {
        span.validate().map_err(WorkspaceError::InvalidReply)?;
        if span.start < previous_end || span.start >= span.end {
            return Err(WorkspaceError::InvalidReply(
                "highlight spans must be ordered and non-overlapping",
            ));
        }
        if !cursor.advance_to(span.start as usize) || !cursor.advance_to(span.end as usize) {
            return Err(WorkspaceError::InvalidReply(
                "highlight span is outside the text",
            ));
        }
        previous_end = span.end;
    }
    Ok(())
}

fn validate_diagnostics(diagnostics: &[NativeDiagnostic]) -> Result<(), WorkspaceError> {
    if diagnostics.len() > MAX_DIAGNOSTICS {
        return Err(WorkspaceError::InvalidReply("too many plugin diagnostics"));
    }
    for diagnostic in diagnostics {
        if diagnostic.code.is_empty()
            || diagnostic.code.len() > MAX_DIAGNOSTIC_CODE_BYTES
            || diagnostic.message.is_empty()
            || diagnostic.message.len() > MAX_DIAGNOSTIC_MESSAGE_BYTES
            || diagnostic
                .message
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        {
            return Err(WorkspaceError::InvalidReply(
                "plugin diagnostic exceeds limits",
            ));
        }
    }
    Ok(())
}

pub(super) fn sanitize_bounded_text(text: &str, max_bytes: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let trimmed = cleaned.trim();
    trimmed[..trimmed.floor_char_boundary(max_bytes)].to_owned()
}

fn normalize_message(message: &str) -> String {
    let normalized = sanitize_bounded_text(message, MAX_DIAGNOSTIC_MESSAGE_BYTES);
    if normalized.is_empty() {
        "Action failed".into()
    } else {
        normalized
    }
}

fn sanitize_multiline_text(text: &str, max_bytes: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_control() && ch != '\n' && ch != '\t' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    cleaned[..cleaned.floor_char_boundary(max_bytes)].to_owned()
}

fn sanitize_optional_title(title: Option<String>) -> Option<String> {
    title
        .map(|text| sanitize_bounded_text(&text, 128))
        .filter(|text| !text.is_empty())
}

fn sanitize_blocks(blocks: Vec<NativeBlock>) -> Vec<NativeBlock> {
    blocks
        .into_iter()
        .map(|block| match block {
            NativeBlock::Metrics { title, items } => NativeBlock::Metrics {
                title: sanitize_optional_title(title),
                items: items
                    .into_iter()
                    .map(|item| NativeMetricItem {
                        label: sanitize_bounded_text(&item.label, 96),
                        value: sanitize_bounded_text(&item.value, 96),
                        detail: item
                            .detail
                            .map(|text| sanitize_bounded_text(&text, 160))
                            .filter(|text| !text.is_empty()),
                    })
                    .collect(),
            },
            NativeBlock::KeyValue { title, items } => NativeBlock::KeyValue {
                title: sanitize_optional_title(title),
                items: items
                    .into_iter()
                    .map(|item| NativeKeyValueItem {
                        label: sanitize_bounded_text(&item.label, 128),
                        value: sanitize_bounded_text(&item.value, 512),
                    })
                    .collect(),
            },
            NativeBlock::Table {
                title,
                columns,
                rows,
            } => NativeBlock::Table {
                title: sanitize_optional_title(title),
                columns: columns
                    .into_iter()
                    .map(|col| sanitize_bounded_text(&col, 96))
                    .collect(),
                rows: rows
                    .into_iter()
                    .map(|row| {
                        row.into_iter()
                            .map(|cell| sanitize_bounded_text(&cell, 256))
                            .collect()
                    })
                    .collect(),
            },
            NativeBlock::Callout {
                tone,
                title,
                message,
            } => NativeBlock::Callout {
                tone,
                title: sanitize_optional_title(title),
                message: sanitize_multiline_text(&message, 1024),
            },
            NativeBlock::Badges { title, items } => NativeBlock::Badges {
                title: sanitize_optional_title(title),
                items: items
                    .into_iter()
                    .map(|item| sanitize_bounded_text(&item, 64))
                    .filter(|item| !item.is_empty())
                    .collect(),
            },
            NativeBlock::Text {
                title,
                content,
                monospace,
            } => NativeBlock::Text {
                title: sanitize_optional_title(title),
                content: sanitize_multiline_text(&content, 8192),
                monospace,
            },
        })
        .collect()
}

fn caret_selection(offset: u32) -> NativeSelection {
    NativeSelection {
        start: offset,
        end: offset,
        direction: NativeSelectionDirection::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_protocol::native_bridge::{
        NativeDiagnosticTarget, NativeTokenKind, MAX_RESULT_COUNT,
    };

    fn context_handle(
        buffers: &mut BufferStore,
        scope: &BufferScope,
        source: &str,
        text: &str,
    ) -> WorkspaceContext {
        WorkspaceContext {
            source: source.into(),
            context: NativeContext {
                type_id: None,
                value: None,
                text: Some(buffers.put(scope, text).unwrap()),
            },
            selection: None,
            indentation: None,
        }
    }

    fn open_config() -> WorkspaceOpen {
        WorkspaceOpen {
            session_id: 1,
            plugin_id: "dev.example.workspace".into(),
            digest: "a".repeat(64),
            auth_generation: 1,
            page_id: "workspace".into(),
            modes: vec![
                WorkspaceModeDefinition {
                    id: "javascript".into(),
                    prefix: "this".into(),
                },
                WorkspaceModeDefinition {
                    id: "jsonpath".into(),
                    prefix: "$".into(),
                },
            ],
            default_mode: "javascript".into(),
            formulas: BTreeMap::from([
                ("javascript".into(), "this".into()),
                ("jsonpath".into(), "$".into()),
            ]),
            indentation: 2,
            selection: None,
            startup: None,
            pending_contexts: Vec::new(),
        }
    }

    fn workspace() -> (NativeWorkspace, BufferStore, BufferScope) {
        let buffers = BufferStore::new();
        let workspace = NativeWorkspace::open(open_config(), &buffers).unwrap();
        let scope = workspace.scope();
        (workspace, buffers, scope)
    }

    fn compute_reply() -> NativeComputeReply {
        NativeComputeReply {
            blocks: Vec::new(),
            formatted: None,
            selection: None,
            output: None,
            count: None,
            spans: Vec::new(),
            output_spans: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    fn paste_reply(replacement: Option<TextHandle>, consumed: bool) -> NativePasteReply {
        NativePasteReply {
            replacement,
            consumed,
        }
    }

    fn action_result(copied: Option<TextHandle>, message: Option<String>) -> NativeActionResult {
        NativeActionResult { copied, message }
    }

    #[test]
    fn startup_input_is_applied_before_last_pending_context_and_duplicates_are_ignored() {
        let mut buffers = BufferStore::new();
        let scope = BufferScope::new(1, "workspace", 1);
        let startup = context_handle(&mut buffers, &scope, "source-a", "{\"start\":1}");
        let mut duplicate = startup.clone();
        duplicate.source = "launcher".into();
        let empty_source = context_handle(&mut buffers, &scope, "", "ignored");
        let last = context_handle(&mut buffers, &scope, "source-b", "{\"final\":2}");
        let mut config = open_config();
        config.startup = Some(startup);
        config.pending_contexts = vec![duplicate, empty_source, last.clone()];

        let mut workspace = NativeWorkspace::open(config, &buffers).unwrap();
        assert_eq!(workspace.input(), "{\"final\":2}");
        assert_eq!(workspace.last_context_source.as_deref(), Some("source-b"));
        assert_eq!(workspace.content_version(), 2);
        assert!(!workspace.edited());

        let mut duplicate_after_open = last.clone();
        duplicate_after_open.context.text = Some(buffers.put(&scope, "{\"final\":2}").unwrap());
        assert!(!workspace
            .context_changed(&duplicate_after_open, &buffers)
            .unwrap());
    }

    #[test]
    fn context_cannot_replace_after_edit_clear_or_during_action_and_late_indent_cannot_override_user(
    ) {
        let (mut workspace, mut buffers, scope) = workspace();
        let initial = context_handle(&mut buffers, &scope, "source", "start");
        assert!(workspace.context_changed(&initial, &buffers).unwrap());
        assert_eq!(workspace.input(), "start");

        let updated = context_handle(&mut buffers, &scope, "source", "updated");
        assert!(workspace.context_changed(&updated, &buffers).unwrap());
        assert_eq!(workspace.input(), "updated");
        let duplicate = context_handle(&mut buffers, &scope, "source", "updated");
        assert!(!workspace.context_changed(&duplicate, &buffers).unwrap());

        assert!(workspace.apply_indentation_preference(4).unwrap());
        assert_eq!(workspace.indentation(), 4);
        workspace.set_indentation(2).unwrap();
        assert_eq!(workspace.indentation_source(), IndentationSource::User);
        assert!(!workspace.apply_indentation_preference(4).unwrap());
        assert_eq!(workspace.indentation(), 2);

        workspace.clear().unwrap();
        assert!(workspace.cleared());
        assert!(workspace.edited());
        let cleared_context = context_handle(&mut buffers, &scope, "new-source", "restore");
        assert!(!workspace
            .context_changed(&cleared_context, &buffers)
            .unwrap());

        workspace.user_edit("draft", caret_selection(5)).unwrap();
        let _action = workspace.begin_action("copy-result").unwrap();
        let busy_context = context_handle(&mut buffers, &scope, "busy-source", "blocked");
        assert!(!workspace.context_changed(&busy_context, &buffers).unwrap());
        assert_eq!(workspace.input(), "draft");
    }

    #[test]
    fn old_request_versions_and_a_b_a_requests_cannot_apply() {
        let (mut workspace, buffers, _) = workspace();
        workspace.user_edit("A", caret_selection(1)).unwrap();
        let first = workspace.schedule_compute().unwrap();
        workspace.user_edit("B", caret_selection(1)).unwrap();
        let second = workspace.run_compute().unwrap();
        workspace.user_edit("A", caret_selection(1)).unwrap();
        let third = workspace.run_compute().unwrap();
        assert!(!workspace.compute_token_is_current(&first));
        assert!(!workspace.compute_token_is_current(&second));
        assert!(workspace.compute_token_is_current(&third));

        let stale = workspace
            .apply_compute(
                &first,
                NativeComputeReply {
                    count: Some(1),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(stale, ComputeOutcome::Stale);
        assert_eq!(workspace.input(), "A");
        assert_eq!(workspace.count(), None);
    }

    #[test]
    fn mode_switching_keeps_formulas_and_invalidates_results() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.set_formula("this").unwrap();
        workspace.set_mode("jsonpath").unwrap();
        assert_eq!(workspace.formula(), "$");
        workspace.set_formula("$.users").unwrap();
        workspace.set_mode("javascript").unwrap();
        assert_eq!(workspace.formula(), "this");
        workspace.set_mode("jsonpath").unwrap();
        assert_eq!(workspace.formula(), "$.users");

        let source = buffers.put(&scope, "{\"a\":1}").unwrap();
        let output = buffers.put(&scope, "1").unwrap();
        workspace
            .user_edit("{\"a\":1}", caret_selection(0))
            .unwrap();
        let token = workspace.run_compute().unwrap();
        let applied = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    blocks: Vec::new(),
                    formatted: Some(source),
                    selection: Some(NativeSelection {
                        start: 1,
                        end: 1,
                        direction: NativeSelectionDirection::Forward,
                    }),
                    output: Some(output),
                    count: Some(1),
                    spans: vec![NativeHighlightSpan {
                        start: 0,
                        end: 7,
                        kind: NativeTokenKind::String,
                    }],
                    diagnostics: vec![NativeDiagnostic {
                        target: NativeDiagnosticTarget::Formula,
                        code: "formula".into(),
                        message: "still formatted".into(),
                        line: Some(1),
                        column: Some(1),
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(
            applied,
            ComputeOutcome::Applied {
                formatted: true,
                has_output: true
            }
        );
        assert!(workspace.output().is_some());
        assert_eq!(workspace.selection().start, 1);
        assert_eq!(workspace.diagnostics().len(), 1);

        workspace.set_mode("javascript").unwrap();
        assert!(workspace.output().is_none());
        assert!(workspace.spans().is_empty());
        assert_eq!(workspace.input(), "{\"a\":1}");
    }

    #[test]
    fn composing_cancels_pending_compute_and_blocks_new_requests() {
        let (mut workspace, buffers, _) = workspace();
        workspace.user_edit("abc", caret_selection(3)).unwrap();
        let pending = workspace.schedule_compute().unwrap();
        workspace.set_composing(true).unwrap();
        assert_eq!(workspace.schedule_compute(), Err(WorkspaceError::Composing));
        assert_eq!(
            workspace
                .apply_compute(&pending, compute_reply(), &buffers,)
                .unwrap(),
            ComputeOutcome::Stale
        );
        workspace.set_composing(false).unwrap();
        assert!(workspace.schedule_compute().is_ok());
    }

    #[test]
    fn composing_whole_document_paste_fails_without_mutating_state() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();
        let token = workspace.run_compute().unwrap();
        let output = buffers.put(&scope, "RESULT").unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    output: Some(output.clone()),
                    count: Some(1),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(workspace.output(), Some(&output));

        workspace.set_composing(true).unwrap();
        let before_version = workspace.content_version();
        let before_seq = workspace.request_seq();
        let before_selection = *workspace.selection();
        assert_eq!(
            workspace.begin_user_paste("replacement", caret_selection(0), true),
            Err(WorkspaceError::Composing)
        );
        assert_eq!(workspace.input(), "source");
        assert_eq!(workspace.selection(), &before_selection);
        assert_eq!(workspace.content_version(), before_version);
        assert_eq!(workspace.request_seq(), before_seq);
        assert_eq!(workspace.output(), Some(&output));
        assert!(workspace.pending_compute.is_none());
        assert!(workspace.pending_paste.is_none());
        assert!(workspace.busy_action_id().is_none());

        workspace.set_composing(false).unwrap();
        let before_seq = workspace.request_seq();
        assert_eq!(
            workspace.begin_user_paste(
                "short",
                NativeSelection {
                    start: 99,
                    end: 99,
                    direction: NativeSelectionDirection::None,
                },
                true,
            ),
            Err(WorkspaceError::InvalidSelection)
        );
        assert_eq!(workspace.input(), "source");
        assert_eq!(workspace.content_version(), before_version);
        assert_eq!(workspace.request_seq(), before_seq);
        assert_eq!(workspace.output(), Some(&output));

        assert!(workspace
            .begin_user_paste("partial", caret_selection(0), false)
            .unwrap()
            .is_none());
        assert_eq!(workspace.input(), "partial");
        assert_eq!(workspace.output(), None);
        assert!(workspace.pending_paste.is_none());
    }

    #[test]
    fn invalidation_clears_busy_action_and_rejects_late_actions() {
        let (mut workspace, buffers, _) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();

        let preference = workspace.begin_action("copy").unwrap();
        assert_eq!(workspace.busy_action_id(), Some("copy"));
        assert!(workspace.apply_indentation_preference(4).unwrap());
        assert!(workspace.busy_action_id().is_none());
        assert!(!workspace.action_token_is_current(&preference));
        assert_eq!(
            workspace
                .apply_action(&preference, Err("late failure".into()), &buffers)
                .unwrap(),
            ActionOutcome::Discarded
        );

        workspace.set_indentation(2).unwrap();
        let indented = workspace.begin_action("copy").unwrap();
        assert_eq!(workspace.busy_action_id(), Some("copy"));
        workspace.set_indentation(4).unwrap();
        assert!(workspace.busy_action_id().is_none());
        assert!(!workspace.action_token_is_current(&indented));
        assert!(workspace.run_compute().is_ok());

        let replacement = workspace.begin_action("copy").unwrap();
        assert_eq!(
            workspace
                .apply_action(&indented, Err("late failure".into()), &buffers)
                .unwrap(),
            ActionOutcome::Discarded
        );
        assert!(workspace.action_token_is_current(&replacement));
        assert_eq!(workspace.busy_action_id(), Some("copy"));

        workspace.set_composing(true).unwrap();
        assert!(workspace.busy_action_id().is_none());
        assert!(!workspace.action_token_is_current(&replacement));
        assert_eq!(
            workspace
                .apply_action(&replacement, Err("late failure".into()), &buffers)
                .unwrap(),
            ActionOutcome::Discarded
        );
        assert!(workspace.busy_action_id().is_none());
    }

    #[test]
    fn stale_paste_reply_is_discarded_and_whole_document_reply_replaces_text() {
        let (mut workspace, mut buffers, scope) = workspace();
        assert!(workspace.begin_paste(false).unwrap().is_none());

        workspace
            .user_edit("\\\"hello\\\"", caret_selection(9))
            .unwrap();
        let first = workspace.begin_paste(true).unwrap().unwrap();
        workspace
            .user_edit("continued", caret_selection(9))
            .unwrap();
        let replacement = buffers.put(&scope, "hello").unwrap();
        assert_eq!(
            workspace
                .apply_paste(
                    &first,
                    paste_reply(Some(replacement.clone()), true),
                    &buffers,
                )
                .unwrap(),
            PasteOutcome::Discarded
        );
        assert_eq!(workspace.input(), "continued");

        let second = workspace.begin_paste(true).unwrap().unwrap();
        assert_eq!(
            workspace
                .apply_paste(&second, paste_reply(Some(replacement), true), &buffers,)
                .unwrap(),
            PasteOutcome::Applied {
                content_version: workspace.content_version()
            }
        );
        assert_eq!(workspace.input(), "hello");
        assert_eq!(workspace.selection().start, 5);
    }

    #[test]
    fn stale_paste_failure_does_not_cancel_a_newer_paste() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("first", caret_selection(5)).unwrap();
        let old = workspace.begin_paste(true).unwrap().unwrap();
        workspace
            .user_edit("continued", caret_selection(9))
            .unwrap();
        let current = workspace.begin_paste(true).unwrap().unwrap();

        assert!(!workspace.cancel_paste_if_current(&old));
        assert!(workspace.paste_token_is_current(&current));

        let replacement = buffers.put(&scope, "\"continued\"").unwrap();
        assert_eq!(
            workspace
                .apply_paste(&current, paste_reply(Some(replacement), true), &buffers,)
                .unwrap(),
            PasteOutcome::Applied {
                content_version: workspace.content_version()
            }
        );
        assert_eq!(workspace.input(), "\"continued\"");
    }

    #[test]
    fn compute_rejects_wrong_scope_overlap_and_oversized_diagnostics_without_mutating() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("abcdef", caret_selection(6)).unwrap();
        let token = workspace.run_compute().unwrap();
        let other_scope = BufferScope::new(1, "other", 1);
        let wrong = buffers.put(&other_scope, "wrong").unwrap();
        let error = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    formatted: Some(wrong),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap_err();
        assert!(matches!(
            error,
            WorkspaceError::Buffer(BufferError::ScopeMismatch)
        ));
        assert_eq!(workspace.input(), "abcdef");

        let token = workspace.run_compute().unwrap();
        let error = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    spans: vec![
                        NativeHighlightSpan {
                            start: 0,
                            end: 3,
                            kind: NativeTokenKind::Key,
                        },
                        NativeHighlightSpan {
                            start: 2,
                            end: 4,
                            kind: NativeTokenKind::String,
                        },
                    ],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap_err();
        assert!(matches!(error, WorkspaceError::InvalidReply(_)));

        workspace.user_edit("short", caret_selection(5)).unwrap();
        let token = workspace.run_compute().unwrap();
        let error = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    count: Some(MAX_RESULT_COUNT as u32 + 1),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap_err();
        assert!(matches!(error, WorkspaceError::InvalidReply(_)));
        assert!(workspace.diagnostics().is_empty());
        assert!(workspace.output().is_none());
        let _ = scope;
    }

    #[test]
    fn formatting_can_succeed_while_formula_diagnostic_remains_and_long_text_downgrades_highlight()
    {
        let (mut workspace, mut buffers, scope) = workspace();
        let long = "x".repeat(MAX_HIGHLIGHT_UTF16 + 10);
        let formatted = buffers.put(&scope, &long).unwrap();
        workspace.user_edit("x", caret_selection(1)).unwrap();
        let token = workspace.run_compute().unwrap();
        let outcome = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    formatted: Some(formatted),
                    selection: Some(caret_selection(3)),
                    spans: vec![NativeHighlightSpan {
                        start: 0,
                        end: 3,
                        kind: NativeTokenKind::String,
                    }],
                    diagnostics: vec![NativeDiagnostic {
                        target: NativeDiagnosticTarget::Formula,
                        code: "E_FORMULA".into(),
                        message: "bad formula".into(),
                        line: Some(1),
                        column: Some(2),
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(
            outcome,
            ComputeOutcome::Applied {
                formatted: true,
                has_output: false
            }
        );
        assert_eq!(workspace.input().len(), MAX_HIGHLIGHT_UTF16 + 10);
        assert!(workspace.highlight_downgraded());
        assert!(workspace.spans().is_empty());
        assert_eq!(workspace.diagnostics().len(), 1);
        assert_eq!(workspace.selection().start, 3);
    }

    #[test]
    fn output_highlight_spans_validate_against_output_and_downgrade_over_budget() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();
        let output = buffers.put(&scope, "{\"flag\":true}").unwrap();
        let token = workspace.run_compute().unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    output: Some(output),
                    count: Some(1),
                    output_spans: vec![
                        NativeHighlightSpan {
                            start: 1,
                            end: 7,
                            kind: NativeTokenKind::Key,
                        },
                        NativeHighlightSpan {
                            start: 8,
                            end: 12,
                            kind: NativeTokenKind::Boolean,
                        },
                    ],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(workspace.output_spans().len(), 2);
        assert_eq!(workspace.output_spans()[0].kind, NativeTokenKind::Key);

        workspace.user_edit("source", caret_selection(6)).unwrap();
        assert!(workspace.output_spans().is_empty());

        let invalid_output = buffers.put(&scope, "{\"flag\":true}").unwrap();
        let token = workspace.run_compute().unwrap();
        let error = workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    output: Some(invalid_output),
                    count: Some(1),
                    output_spans: vec![NativeHighlightSpan {
                        start: 0,
                        end: 99,
                        kind: NativeTokenKind::Key,
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap_err();
        assert!(matches!(error, WorkspaceError::InvalidReply(_)));
        assert!(workspace.output_spans().is_empty());

        let long = buffers
            .put(&scope, "x".repeat(MAX_HIGHLIGHT_UTF16 + 10))
            .unwrap();
        let token = workspace.run_compute().unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    output: Some(long),
                    count: Some(1),
                    output_spans: vec![NativeHighlightSpan {
                        start: 0,
                        end: 1,
                        kind: NativeTokenKind::String,
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert!(workspace.output_spans().is_empty());
    }

    #[test]
    fn action_busy_is_single_flight_failure_releases_and_success_returns_current_clipboard() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();

        let failed = workspace.begin_action("copy-source").unwrap();
        assert_eq!(
            workspace.begin_action("copy-source"),
            Err(WorkspaceError::Busy)
        );
        assert_eq!(
            workspace
                .apply_action(&failed, Err("denied".into()), &buffers)
                .unwrap(),
            ActionOutcome::Failed {
                message: "denied".into()
            }
        );
        assert!(workspace.busy_action_id().is_none());

        let copied = buffers.put(&scope, "copy bytes").unwrap();
        let token = workspace.begin_action("copy-source").unwrap();
        let outcome = workspace
            .apply_action(
                &token,
                Ok(action_result(Some(copied.clone()), Some("copied".into()))),
                &buffers,
            )
            .unwrap();
        let ActionOutcome::Completed {
            clipboard: Some(pending),
            message,
        } = outcome
        else {
            panic!("expected one clipboard write");
        };
        assert_eq!(pending.text(), "copy bytes");
        assert_eq!(pending.bytes(), 10);
        assert_eq!(pending.handle(), &copied);
        assert_eq!(message.as_deref(), Some("copied"));
        assert!(workspace.can_write_clipboard(&pending));

        // A user edit after the action completed revokes pending copy qualification.
        workspace.user_edit("changed", caret_selection(7)).unwrap();
        assert!(!workspace.can_write_clipboard(&pending));
    }

    #[test]
    fn token_aware_action_cleanup_never_cancels_another_action() {
        let (mut workspace, buffers, _) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();
        let running = workspace.begin_action("first").unwrap();
        assert_eq!(workspace.begin_action("second"), Err(WorkspaceError::Busy));
        assert!(workspace.action_token_is_current(&running));

        let mut stale = running.clone();
        stale.action_seq = stale.action_seq.saturating_add(1);
        assert!(!workspace.cancel_action_if_current(&stale));
        assert!(workspace.action_token_is_current(&running));

        workspace.user_edit("edited", caret_selection(6)).unwrap();
        let replacement = workspace.begin_action("second").unwrap();
        assert!(!workspace.cancel_action_if_current(&running));
        assert!(workspace.action_token_is_current(&replacement));
        assert_eq!(
            workspace
                .apply_action(&running, Err("late failure".into()), &buffers)
                .unwrap(),
            ActionOutcome::Discarded
        );
        assert!(workspace.action_token_is_current(&replacement));
    }

    #[test]
    fn action_cannot_originate_from_a_foreign_generation_scope() {
        let (mut workspace, mut buffers, _) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();
        let token = workspace.begin_action("copy-source").unwrap();
        let foreign = buffers
            .put(&BufferScope::new(1, "workspace", 2), "foreign")
            .unwrap();
        let error = workspace
            .apply_action(&token, Ok(action_result(Some(foreign), None)), &buffers)
            .unwrap_err();
        assert!(matches!(
            error,
            WorkspaceError::Buffer(BufferError::ScopeMismatch)
        ));
        assert!(workspace.busy_action_id().is_none());
    }

    #[test]
    fn suspend_revokes_output_and_restore_changes_generation_while_retaining_draft() {
        let (mut workspace, mut buffers, scope) = workspace();
        let output = buffers.put(&scope, "result").unwrap();
        workspace.user_edit("draft", caret_selection(5)).unwrap();
        let pending = workspace.run_compute().unwrap();
        let outcome = workspace
            .apply_compute(
                &pending,
                NativeComputeReply {
                    output: Some(output.clone()),
                    count: Some(3),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert_eq!(
            outcome,
            ComputeOutcome::Applied {
                formatted: false,
                has_output: true
            }
        );

        let next_token = workspace.run_compute().unwrap();
        workspace.suspend();
        assert_eq!(workspace.lifecycle(), WorkspaceLifecycle::Suspended);
        assert_eq!(workspace.auth_generation(), 0);
        assert!(workspace.output().is_none());
        assert!(workspace.busy_action_id().is_none());
        assert_eq!(
            workspace
                .apply_compute(
                    &next_token,
                    NativeComputeReply {
                        output: Some(output.clone()),
                        count: Some(4),
                        ..compute_reply()
                    },
                    &buffers,
                )
                .unwrap(),
            ComputeOutcome::Stale
        );

        let old_scope = workspace.scope();
        let restored = workspace.restore(&mut buffers, 9).unwrap();
        assert_eq!(workspace.generation(), old_scope.generation + 1);
        assert_eq!(workspace.auth_generation(), 9);
        assert_eq!(workspace.input(), "draft");
        assert_eq!(workspace.lifecycle(), WorkspaceLifecycle::Active);
        assert_eq!(restored.generation, workspace.generation());
        assert_eq!(buffers.get(&old_scope, &output), Err(BufferError::Missing));
        assert_eq!(buffers.get(&restored, &output), Err(BufferError::Missing));

        let current = workspace.run_compute().unwrap();
        assert!(
            workspace
                .apply_compute(
                    &current,
                    NativeComputeReply {
                        count: Some(1),
                        ..compute_reply()
                    },
                    &buffers,
                )
                .unwrap()
                != ComputeOutcome::Stale
        );
    }

    #[test]
    fn edit_suspend_and_restore_revoke_pending_action_clipboard_qualification() {
        let (mut workspace, mut buffers, scope) = workspace();
        let first = buffers.put(&scope, "first").unwrap();
        workspace.user_edit("draft", caret_selection(5)).unwrap();
        let action = workspace.begin_action("copy").unwrap();
        workspace.user_edit("edited", caret_selection(6)).unwrap();
        assert!(workspace.busy_action_id().is_none());
        assert_eq!(
            workspace
                .apply_action(&action, Ok(action_result(Some(first), None)), &buffers,)
                .unwrap(),
            ActionOutcome::Discarded
        );

        let second = workspace.begin_action("copy").unwrap();
        workspace.suspend();
        assert!(workspace.busy_action_id().is_none());
        let scope = workspace.restore(&mut buffers, 7).unwrap();
        let copied = buffers.put(&scope, "second").unwrap();
        assert_eq!(
            workspace
                .apply_action(&second, Ok(action_result(Some(copied), None)), &buffers,)
                .unwrap(),
            ActionOutcome::Discarded
        );
        assert_eq!(workspace.input(), "edited");
    }

    #[test]
    fn expire_drops_scope_buffers_and_clears_draft_and_requests() {
        let (mut workspace, mut buffers, scope) = workspace();
        let handle = buffers.put(&scope, "temporary").unwrap();
        workspace.user_edit("draft", caret_selection(5)).unwrap();
        let _ = workspace.run_compute().unwrap();
        let dropped = workspace.expire(&mut buffers);
        assert_eq!(dropped, 1);
        assert_eq!(workspace.lifecycle(), WorkspaceLifecycle::Expired);
        assert!(workspace.input().is_empty());
        assert!(workspace.output().is_none());
        assert_eq!(buffers.used_bytes(&scope), 0);
        assert_eq!(buffers.get(&scope, &handle), Err(BufferError::Missing));
        assert_eq!(workspace.expire(&mut buffers), 0);
        assert!(workspace.restore(&mut buffers, 3).is_err());
    }

    #[test]
    fn selection_and_formula_budgets_reject_invalid_utf16_boundaries_and_oversize() {
        let (mut workspace, _, _) = workspace();
        assert_eq!(
            workspace.user_edit(
                "😀",
                NativeSelection {
                    start: 1,
                    end: 1,
                    direction: NativeSelectionDirection::Forward,
                }
            ),
            Err(WorkspaceError::InvalidSelection)
        );
        assert_eq!(
            workspace.set_formula("x".repeat(MAX_FORMULA_UTF16 + 1)),
            Err(WorkspaceError::InvalidFormula)
        );
        assert_eq!(
            workspace.user_edit("x".repeat(MAX_TEXT_BYTES + 1), caret_selection(0)),
            Err(WorkspaceError::InvalidText)
        );
    }

    #[test]
    fn duplicate_context_keeps_pending_compute_and_new_context_replaces_it() {
        let (mut workspace, mut buffers, scope) = workspace();
        let initial = context_handle(&mut buffers, &scope, "source-a", "first");
        assert!(workspace.context_changed(&initial, &buffers).unwrap());
        let token = workspace.schedule_compute().unwrap();
        assert!(workspace.compute_token_is_current(&token));

        let duplicate = context_handle(&mut buffers, &scope, "source-a", "first");
        assert!(!workspace.context_changed(&duplicate, &buffers).unwrap());
        assert!(workspace.compute_token_is_current(&token));

        let replacement = context_handle(&mut buffers, &scope, "source-b", "second");
        assert!(workspace.context_changed(&replacement, &buffers).unwrap());
        assert_eq!(workspace.input(), "second");
        assert!(!workspace.compute_token_is_current(&token));
        assert!(workspace.pending_compute.is_none());
    }

    #[test]
    fn finish_compute_clears_only_matching_pending_token() {
        let (mut workspace, _, _) = workspace();
        let first = workspace.schedule_compute().unwrap();
        let second = workspace.run_compute().unwrap();
        workspace.finish_compute(&first);
        assert!(workspace.compute_token_is_current(&second));
        workspace.finish_compute(&second);
        assert!(!workspace.compute_token_is_current(&second));
        assert!(workspace.pending_compute.is_none());
    }

    #[test]
    fn input_formatted_survives_formula_changes_and_resets_on_content_changes() {
        let (mut workspace, mut buffers, scope) = workspace();
        workspace.user_edit("source", caret_selection(6)).unwrap();
        let token = workspace.run_compute().unwrap();
        let formatted = buffers.put(&scope, "FORMATTED").unwrap();
        let output = buffers.put(&scope, "OUTCOME").unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    formatted: Some(formatted),
                    output: Some(output),
                    count: Some(1),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert!(workspace.input_formatted());

        workspace.set_formula("$[0]").unwrap();
        assert!(workspace.input_formatted());
        workspace.set_mode("javascript").unwrap();
        assert!(workspace.input_formatted());
        workspace.user_edit("changed", caret_selection(7)).unwrap();
        assert!(!workspace.input_formatted());

        let token = workspace.run_compute().unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    diagnostics: vec![NativeDiagnostic {
                        target: NativeDiagnosticTarget::Formula,
                        code: "BAD".into(),
                        message: "bad formula".into(),
                        line: None,
                        column: None,
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert!(workspace.input_formatted());

        let token = workspace.run_compute().unwrap();
        workspace
            .apply_compute(
                &token,
                NativeComputeReply {
                    diagnostics: vec![NativeDiagnostic {
                        target: NativeDiagnosticTarget::Input,
                        code: "BAD".into(),
                        message: "bad input".into(),
                        line: None,
                        column: None,
                    }],
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert!(!workspace.input_formatted());
    }

    #[test]
    fn validate_spans_single_pass_handles_utf16_boundaries_and_max_spans() {
        let span = |start, end| NativeHighlightSpan {
            start,
            end,
            kind: NativeTokenKind::Key,
        };
        assert!(validate_spans("", &[]).is_ok());
        assert!(validate_spans("", &[span(0, 1)]).is_err());
        assert!(validate_spans("😀a", &[span(0, 1)]).is_err());
        assert!(validate_spans("😀a", &[span(1, 2)]).is_err());
        assert!(validate_spans("😀a", &[span(0, 2), span(2, 3)]).is_ok());
        assert!(validate_spans("你好world", &[span(0, 2), span(2, 7)]).is_ok());
        assert!(validate_spans("abcd", &[span(2, 3), span(0, 1)]).is_err());
        assert!(validate_spans("abcd", &[span(0, 2), span(1, 3)]).is_err());
        assert!(validate_spans("abcd", &[span(1, 1)]).is_err());
        let mut text = String::from("[");
        let mut spans = Vec::with_capacity(MAX_HIGHLIGHT_SPANS);
        for i in 0..MAX_HIGHLIGHT_SPANS {
            let start = text.len() as u32;
            text.push('0');
            spans.push(span(start, start + 1));
            if i + 1 < MAX_HIGHLIGHT_SPANS {
                text.push_str(", ");
            }
        }
        text.push(']');
        assert!(validate_spans(&text, &spans).is_ok());
    }

    #[test]
    fn compute_does_not_overwrite_newer_selection_when_input_is_unchanged() {
        let mut buffers = BufferStore::default();
        let mut ws = NativeWorkspace::open(open_config(), &buffers).unwrap();
        ws.user_edit("{\"a\":1}", caret_selection(0)).unwrap();

        let token = ws.run_compute().unwrap();
        // User moves/edits selection while compute is in flight.
        ws.selection = caret_selection(4);
        ws.selection_version = ws.selection_version.saturating_add(1);

        let outcome = ws
            .apply_compute(
                &token,
                NativeComputeReply {
                    selection: Some(caret_selection(0)),
                    ..compute_reply()
                },
                &buffers,
            )
            .unwrap();
        assert!(matches!(
            outcome,
            ComputeOutcome::Applied {
                formatted: false,
                ..
            }
        ));
        assert_eq!(ws.selection(), &caret_selection(4));
        let _ = &mut buffers;
    }
}
