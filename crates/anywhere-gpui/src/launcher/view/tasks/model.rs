use crate::host::{ExecutionDetail, ExecutionRow};
use anywhere_protocol::ExecutionSessionStatus;

#[derive(Clone, Debug)]
struct CachedTaskOutput {
    text: gpui_kit::SharedString,
    lines: std::sync::Arc<Vec<std::ops::Range<usize>>>,
    longest_line: Option<usize>,
    completed_max_cols: usize,
    completed_longest_index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowOutputRequest {
    pub task_id: String,
    pub diagnostics: bool,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum StopConfirmationChoice {
    #[default]
    Cancel,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StopTaskConfirmation {
    pub(super) task_id: String,
    pub(super) title: String,
    pub(super) target: String,
}

#[derive(Debug)]
pub struct TasksPageModel {
    output_cache: Option<CachedTaskOutput>,
    visible_cache: Option<(String, usize, std::sync::Arc<[usize]>)>,
    pub rows: Vec<ExecutionRow>,
    pub selected: usize,
    pub detail: Option<ExecutionDetail>,
    pub detail_request: u64,
    detail_in_flight: bool,
    pub filter: String,
    pub follow_output: bool,
    pub follow_output_request: bool,
    follow_output_generation: u64,
    pub diagnostics: bool,
    pub command_details_open: bool,
    pub tool_options_open: bool,
    pub tool_option_selected: usize,
    pub task_actions_open: bool,
    pub task_action_selected: usize,
    pub refresh_generation: u64,
    pub pending_selection: Option<String>,
    pub refresh_cancel: Option<tokio::sync::oneshot::Sender<()>>,
    pub(super) stop_confirmation: Option<StopTaskConfirmation>,
    pub(super) stop_confirmation_choice: StopConfirmationChoice,
}

impl Default for TasksPageModel {
    fn default() -> Self {
        Self {
            output_cache: None,
            visible_cache: None,
            rows: Vec::new(),
            selected: 0,
            detail: None,
            detail_request: 0,
            detail_in_flight: false,
            filter: String::new(),
            follow_output: true,
            follow_output_request: false,
            follow_output_generation: 0,
            diagnostics: false,
            command_details_open: false,
            tool_options_open: false,
            tool_option_selected: 0,
            task_actions_open: false,
            task_action_selected: 0,
            refresh_generation: 0,
            pending_selection: None,
            refresh_cancel: None,
            stop_confirmation: None,
            stop_confirmation_choice: StopConfirmationChoice::Cancel,
        }
    }
}

impl TasksPageModel {
    pub(crate) fn release_workspace(&mut self) {
        *self = Self {
            detail_request: self.detail_request,
            refresh_generation: self.refresh_generation,
            follow_output_generation: self.follow_output_generation.wrapping_add(1),
            ..Default::default()
        };
    }

    pub fn apply_rows(&mut self, rows: Vec<ExecutionRow>) {
        let previous_id = self.selected_row().map(|row| row.id.clone());
        let previous_visible_position = self
            .visible_indices()
            .iter()
            .position(|index| *index == self.selected);
        self.rows = rows;
        self.rebuild_visible_cache();
        let visible = self.visible_indices();
        if visible.is_empty() {
            self.selected = 0;
            self.clear_detail();
            self.tool_options_open = false;
            self.tool_option_selected = 0;
            self.task_actions_open = false;
            self.task_action_selected = 0;
            return;
        }
        self.selected = previous_id
            .as_ref()
            .and_then(|id| {
                visible
                    .iter()
                    .copied()
                    .find(|index| self.rows[*index].id.as_str() == id.as_str())
            })
            .unwrap_or_else(|| {
                let position = previous_visible_position
                    .unwrap_or(0)
                    .min(visible.len() - 1);
                visible[position]
            });
        let selection_changed = self.selected_row().map(|row| &row.id) != previous_id.as_ref();
        if selection_changed {
            self.clear_detail();
            self.tool_options_open = false;
            self.tool_option_selected = 0;
            self.task_actions_open = false;
            self.task_action_selected = 0;
        }
    }

    pub fn selected_row(&self) -> Option<&ExecutionRow> {
        self.visible_indices()
            .binary_search(&self.selected)
            .ok()
            .and_then(|_| self.rows.get(self.selected))
    }

    pub fn detail_is_current(&self) -> bool {
        match (&self.detail, self.selected_row()) {
            (Some(detail), Some(row)) => {
                let detail = &detail.row;
                // List and detail are read separately. A detail can already
                // include newer output or the terminal transition.
                detail.id == row.id
                    && detail.output_revision >= row.output_revision
                    && (detail.status == row.status
                        || row.status == ExecutionSessionStatus::Running
                        || (row.status == ExecutionSessionStatus::Stopping
                            && !detail.status.is_active()))
            }
            (None, None) => true,
            (None, Some(_)) | (Some(_), None) => false,
        }
    }

    fn rebuild_visible_cache(&mut self) {
        let terms = task_filter_terms(&self.filter);
        let indices: std::sync::Arc<[usize]> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| task_matches_filter(row, &terms))
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
            .into();
        self.visible_cache = Some((self.filter.clone(), self.rows.len(), indices));
    }

    pub fn visible_indices(&self) -> std::sync::Arc<[usize]> {
        if let Some((cached_filter, cached_len, indices)) = &self.visible_cache {
            if cached_filter == &self.filter && *cached_len == self.rows.len() {
                return indices.clone();
            }
        }
        let terms = task_filter_terms(&self.filter);
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| task_matches_filter(row, &terms))
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
            .into()
    }

    pub fn request_follow_output(&mut self) {
        self.follow_output = true;
        self.follow_output_request = true;
        self.follow_output_generation = self.follow_output_generation.wrapping_add(1);
    }

    pub fn set_diagnostics(&mut self, diagnostics: bool) {
        if self.diagnostics != diagnostics {
            self.diagnostics = diagnostics;
        }
        self.request_follow_output();
    }

    pub fn output_lines_and_longest(
        &mut self,
        text: gpui_kit::SharedString,
    ) -> (std::sync::Arc<Vec<std::ops::Range<usize>>>, Option<usize>) {
        if let Some(cached) = &self.output_cache {
            if cached.text.as_ptr() == text.as_ptr() && cached.text.len() == text.len() {
                return (cached.lines.clone(), cached.longest_line);
            }
        }
        let incremental = self.output_cache.take().and_then(|mut cached| {
            if text.len() > cached.text.len()
                && text.starts_with(cached.text.as_str())
                && !cached.lines.is_empty()
            {
                let lines = std::sync::Arc::make_mut(&mut cached.lines);
                let last_start = lines.pop()?.start;
                Some((
                    cached.lines,
                    last_start,
                    cached.completed_max_cols,
                    cached.completed_longest_index,
                ))
            } else {
                None
            }
        });
        let (mut lines_arc, scan_start, mut max_cols, mut longest_index) =
            incremental.unwrap_or_else(|| (std::sync::Arc::new(Vec::new()), 0, 0usize, None));
        let lines = std::sync::Arc::make_mut(&mut lines_arc);
        let mut start = scan_start;
        let mut count = 0usize;
        let mut current_cols = 0usize;
        for (offset, character) in text[scan_start..].char_indices() {
            let index = scan_start + offset;
            if character == '\n' || count == 256 {
                let line_idx = lines.len();
                if longest_index.is_none() || current_cols > max_cols {
                    max_cols = current_cols;
                    longest_index = Some(line_idx);
                }
                lines.push(start..index);
                start = if character == '\n' { index + 1 } else { index };
                count = 0;
                current_cols = 0;
            }
            if character != '\n' {
                count += 1;
                current_cols += if character.is_ascii() { 1 } else { 2 };
            }
        }
        let completed_max_cols = max_cols;
        let completed_longest_index = longest_index;
        let line_idx = lines.len();
        if longest_index.is_none() || current_cols > max_cols {
            longest_index = Some(line_idx);
        }
        lines.push(start..text.len());
        self.output_cache = Some(CachedTaskOutput {
            text,
            lines: lines_arc.clone(),
            longest_line: longest_index,
            completed_max_cols,
            completed_longest_index,
        });
        (lines_arc, longest_index)
    }

    pub fn output_lines(
        &mut self,
        text: gpui_kit::SharedString,
    ) -> std::sync::Arc<Vec<std::ops::Range<usize>>> {
        self.output_lines_and_longest(text).0
    }

    pub fn take_follow_output_request(&mut self) -> bool {
        std::mem::take(&mut self.follow_output_request) && self.follow_output
    }

    pub fn take_follow_output_request_for(
        &mut self,
        task_id: &str,
        diagnostics: bool,
    ) -> Option<FollowOutputRequest> {
        if !self.take_follow_output_request() {
            return None;
        }
        Some(FollowOutputRequest {
            task_id: task_id.to_owned(),
            diagnostics,
            generation: self.follow_output_generation,
        })
    }

    pub fn is_follow_output_request_current(
        &self,
        request: &FollowOutputRequest,
        detail_visible: bool,
    ) -> bool {
        detail_visible
            && self.follow_output
            && self.follow_output_generation == request.generation
            && self.diagnostics == request.diagnostics
            && self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.row.id == request.task_id)
    }

    pub fn rearm_follow_output_if_hidden(&mut self, request: &FollowOutputRequest) {
        if self.follow_output
            && self.follow_output_generation == request.generation
            && self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.row.id == request.task_id)
        {
            self.follow_output_request = true;
        }
    }

    pub fn update_follow_output(&mut self, offset: gpui_kit::Pixels, maximum: gpui_kit::Pixels) {
        self.follow_output = offset + maximum <= gpui_kit::px(24.);
        if !self.follow_output {
            self.follow_output_request = false;
            self.follow_output_generation = self.follow_output_generation.wrapping_add(1);
        }
    }

    pub fn set_filter(&mut self, filter: String) {
        self.filter = filter;
        self.rebuild_visible_cache();
        let visible = self.visible_indices();
        if !visible.contains(&self.selected) {
            self.selected = visible.first().copied().unwrap_or(0);
            self.clear_detail();
            self.task_actions_open = false;
            self.task_action_selected = 0;
        }
    }

    pub fn select_next_visible(&mut self) {
        self.select_visible_relative(1);
    }

    pub fn select_previous_visible(&mut self) {
        self.select_visible_relative(-1);
    }

    fn select_visible_relative(&mut self, direction: isize) {
        let visible = self.visible_indices();
        if visible.is_empty() {
            return;
        }
        let position = visible
            .iter()
            .position(|index| *index == self.selected)
            .map(|index| index as isize)
            .unwrap_or(-1);
        let target = (position + direction).clamp(0, visible.len() as isize - 1) as usize;
        self.selected = visible[target];
    }

    pub fn clear_detail(&mut self) {
        self.detail = None;
        self.output_cache = None;
        self.follow_output_request = false;
        self.follow_output_generation = self.follow_output_generation.wrapping_add(1);
        self.detail_request = self.detail_request.wrapping_add(1);
        self.detail_in_flight = false;
    }

    pub fn begin_detail_request(&mut self) -> Option<u64> {
        if self.detail_in_flight {
            return None;
        }
        self.detail_request = self.detail_request.wrapping_add(1);
        self.detail_in_flight = true;
        Some(self.detail_request)
    }

    pub fn finish_detail_request(&mut self, request_id: u64) -> bool {
        request_id == self.detail_request && std::mem::take(&mut self.detail_in_flight)
    }

    pub fn apply_detail(&mut self, detail: ExecutionDetail) {
        if self
            .selected_row()
            .is_some_and(|row| row.id == detail.row.id)
        {
            self.detail = Some(detail);
        }
    }

    pub(super) fn stoppable_row(&self, task_id: &str) -> Option<&ExecutionRow> {
        self.rows
            .iter()
            .find(|row| row.id == task_id && row.status == ExecutionSessionStatus::Running)
    }

    pub(in crate::launcher::view) fn stop_confirmation_open(&self) -> bool {
        self.stop_confirmation.is_some()
    }
}

fn task_filter_terms(filter: &str) -> Vec<String> {
    filter.split_whitespace().map(str::to_lowercase).collect()
}

fn task_matches_filter(row: &ExecutionRow, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let title = row.title.to_lowercase();
    let mut directory = None;
    terms.iter().all(|term| {
        title.contains(term)
            || directory
                .get_or_insert_with(|| row.directory.to_lowercase())
                .contains(term)
    })
}
