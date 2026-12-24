//! Keep file search results in their immutable Core snapshot. Navigation needs
//! an ID and availability. Only a visible or explicitly requested row needs text.
use super::{LauncherRow, Locale};
use anywhere_protocol::{CandidateKind, CandidateList};
use std::{borrow::Cow, collections::HashSet};

#[derive(Clone, Debug)]
pub struct LauncherRows(Storage);

#[derive(Clone, Debug)]
enum Storage {
    Projected(Vec<LauncherRow>),
    Files {
        candidates: CandidateList,
        /// `(page_index, row_index)` into `candidates`.
        indices: Vec<(u32, u32)>,
        locale: Locale,
    },
}

impl LauncherRows {
    pub(super) fn files(candidates: &CandidateList, locale: Locale) -> Option<Self> {
        let mut seen = HashSet::with_capacity(candidates.len());
        let mut indices = Vec::with_capacity(candidates.len());
        for page_index in 0..candidates.page_count() {
            let page = candidates.page(page_index)?;
            for (row_index, row) in page.iter().enumerate() {
                if row.kind != CandidateKind::File || row.is_menu {
                    return None;
                }
                if row.availability.is_visible() && seen.insert(row.id.as_str()) {
                    indices.push((
                        u32::try_from(page_index).ok()?,
                        u32::try_from(row_index).ok()?,
                    ));
                }
            }
        }
        Some(Self(Storage::Files {
            candidates: candidates.clone(),
            indices,
            locale,
        }))
    }

    /// Incrementally index newly appended file-search pages without rescanning
    /// previously indexed rows. Core guarantees cross-page ID uniqueness for
    /// appended `FileSearch` pages via `execution.file_candidate_indices`.
    pub(super) fn extend_files(&mut self, next: &CandidateList, locale: Locale) -> bool {
        let Storage::Files {
            candidates,
            indices,
            locale: current_locale,
        } = &mut self.0
        else {
            return false;
        };
        if *current_locale != locale || !CandidateList::extends(next, candidates) {
            return false;
        }
        let start_page = candidates.page_count();
        let end_page = next.page_count();
        let mut added = Vec::new();
        for page_index in start_page..end_page {
            let Some(page) = next.page(page_index) else {
                return false;
            };
            let Ok(page_idx) = u32::try_from(page_index) else {
                return false;
            };
            for (row_index, row) in page.iter().enumerate() {
                if row.kind != CandidateKind::File || row.is_menu {
                    return false;
                }
                if row.availability.is_visible() {
                    let Ok(row_idx) = u32::try_from(row_index) else {
                        return false;
                    };
                    added.push((page_idx, row_idx));
                }
            }
        }
        indices.extend(added);
        *candidates = next.clone();
        true
    }

    pub fn len(&self) -> usize {
        match &self.0 {
            Storage::Projected(rows) => rows.len(),
            Storage::Files { indices, .. } => indices.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn clear(&mut self) {
        *self = Vec::new().into();
    }

    pub fn get(&self, index: usize) -> Option<Cow<'_, LauncherRow>> {
        match &self.0 {
            Storage::Projected(rows) => rows.get(index).map(Cow::Borrowed),
            Storage::Files {
                candidates,
                indices,
                locale,
            } => {
                let &(page_index, row_index) = indices.get(index)?;
                let candidate = candidates
                    .page(page_index as usize)?
                    .get(row_index as usize)?;
                Some(Cow::Owned(LauncherRow::from_protocol(
                    candidate, None, *locale,
                )))
            }
        }
    }

    pub(in crate::launcher) fn id(&self, index: usize) -> Option<&str> {
        match &self.0 {
            Storage::Projected(rows) => rows.get(index).map(|row| row.id.as_str()),
            Storage::Files {
                candidates,
                indices,
                ..
            } => {
                let &(page_index, row_index) = indices.get(index)?;
                Some(
                    candidates
                        .page(page_index as usize)?
                        .get(row_index as usize)?
                        .id
                        .as_str(),
                )
            }
        }
    }

    pub(in crate::launcher) fn enabled(&self, index: usize) -> bool {
        match &self.0 {
            Storage::Projected(rows) => rows.get(index).is_some_and(|row| row.enabled),
            Storage::Files {
                candidates,
                indices,
                ..
            } => indices.get(index).is_some_and(|&(page_index, row_index)| {
                candidates
                    .page(page_index as usize)
                    .and_then(|page| page.get(row_index as usize))
                    .is_some_and(|row| row.availability.is_executable())
            }),
        }
    }

    pub(super) fn position(&self, id: &str) -> Option<usize> {
        (0..self.len()).find(|&i| self.id(i) == Some(id))
    }

    // Menus and application icon requests only consult non-file rows.
    pub(in crate::launcher) fn projected(&self) -> &[LauncherRow] {
        match &self.0 {
            Storage::Projected(rows) => rows,
            Storage::Files { .. } => &[],
        }
    }

    pub fn loaded_file_page_count(&self) -> usize {
        match &self.0 {
            Storage::Projected(_) => 0,
            Storage::Files { candidates, .. } => candidates.page_count(),
        }
    }

    pub fn loaded_file_candidate_count(&self) -> usize {
        match &self.0 {
            Storage::Projected(_) => 0,
            Storage::Files { candidates, .. } => candidates.len(),
        }
    }
}

impl From<Vec<LauncherRow>> for LauncherRows {
    fn from(rows: Vec<LauncherRow>) -> Self {
        Self(Storage::Projected(rows))
    }
}

impl FromIterator<LauncherRow> for LauncherRows {
    fn from_iter<T: IntoIterator<Item = LauncherRow>>(rows: T) -> Self {
        Vec::from_iter(rows).into()
    }
}
