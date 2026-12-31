//! Query-local external sorting. A loaded batch consumes a cursor instead of
//! re-ranking the whole match file. New committed records merge into the unread tail.
use super::scan::{
    read_match_record, write_match_record, RankedHit, ScanPage, ScanStore, PAGE_SIZE,
};
use anyhow::{bail, Result};
use std::{
    collections::{BinaryHeap, HashSet, VecDeque},
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
const FAN_IN: usize = 16;
#[cfg(not(test))]
const SORT_BYTES: usize = 4 * 1024 * 1024;
#[cfg(test)]
const SORT_BYTES: usize = 1024 * 1024;
#[cfg(not(test))]
const SORT_ITEMS: usize = 4096;
#[cfg(test)]
const SORT_ITEMS: usize = 512;

struct RunCursor {
    chunks: VecDeque<PathBuf>,
    offset: u64,
    remaining_bytes: u64,
}

impl RunCursor {
    fn single(path: PathBuf, bytes: u64) -> Self {
        let mut chunks = VecDeque::with_capacity(1);
        chunks.push_back(path);
        Self {
            chunks,
            offset: 0,
            remaining_bytes: bytes,
        }
    }

    fn remaining(&self) -> u64 {
        self.remaining_bytes
    }

    fn is_exhausted(&self) -> bool {
        self.chunks.is_empty()
    }

    fn max_unreclaimed_bytes(&self) -> u64 {
        if self.chunks.is_empty() {
            return 0;
        }
        if self.chunks.len() == 1 {
            return self.remaining_bytes;
        }
        let mut max_chunk = 0u64;
        for (idx, path) in self.chunks.iter().enumerate() {
            let len = std::fs::metadata(path)
                .map(|meta| meta.len())
                .unwrap_or(self.remaining_bytes);
            let unread = if idx == 0 {
                len.saturating_sub(self.offset)
            } else {
                len
            };
            max_chunk = max_chunk.max(unread);
        }
        max_chunk.min(self.remaining_bytes)
    }
}

struct RunReader {
    reader: Option<BufReader<File>>,
}

impl RunReader {
    fn open(cursor: &RunCursor) -> Result<Self> {
        let Some(path) = cursor.chunks.front() else {
            return Ok(Self { reader: None });
        };
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(cursor.offset))?;
        Ok(Self {
            reader: Some(BufReader::new(file)),
        })
    }

    /// Read the next record from this run. When the current chunk reaches EOF,
    /// close and delete that chunk immediately so its storage budget is reclaimed
    /// before reading the next chunk.
    fn next_record(
        &mut self,
        cursor: &mut RunCursor,
        store: &ScanStore,
        allocated: &mut HashSet<PathBuf>,
    ) -> Result<Option<(RankedHit, u64)>> {
        loop {
            let Some(reader) = self.reader.as_mut() else {
                return Ok(None);
            };
            if let Some((hit, bytes)) = read_match_record(reader)? {
                return Ok(Some((hit, bytes)));
            }
            self.reader = None;
            if let Some(finished) = cursor.chunks.pop_front() {
                let _ = store.remove_run(&finished);
                allocated.remove(&finished);
            }
            cursor.offset = 0;
            if let Some(next_path) = cursor.chunks.front() {
                let file = File::open(next_path)?;
                self.reader = Some(BufReader::new(file));
            } else {
                return Ok(None);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct ContinuousResults {
    boundary: u64,
    runs: Vec<RunCursor>,
    serial: u64,
    allocated: HashSet<PathBuf>,
    seen: HashSet<PathBuf>,
    seeded: bool,
}
struct Head {
    hit: RankedHit,
    source: usize,
    next_offset: u64,
    record_bytes: u64,
}
impl PartialEq for Head {
    fn eq(&self, other: &Self) -> bool {
        self.hit.compare(&other.hit).is_eq()
            && self.source == other.source
            && self.next_offset == other.next_offset
            && self.record_bytes == other.record_bytes
    }
}
impl Eq for Head {}
impl PartialOrd for Head {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Head {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.hit
            .compare(&other.hit)
            .reverse()
            .then(self.source.cmp(&other.source))
            .then(self.next_offset.cmp(&other.next_offset))
    }
}
fn check(cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
    if cancelled() {
        bail!("search cancelled")
    }
    Ok(())
}
impl ContinuousResults {
    pub fn invalidate(&mut self, store: &ScanStore) {
        self.boundary = 0;
        self.runs.clear();
        self.seen = HashSet::new();
        self.seeded = false;
        for path in self.allocated.drain() {
            let _ = store.remove_run(&path);
        }
    }

    pub fn needs_displayed_seed(&self) -> bool {
        !self.seeded
    }

    fn path(&mut self, directory: &Path) -> PathBuf {
        self.serial += 1;
        let path = directory.join(format!("sorted-{}", self.serial));
        self.allocated.insert(path.clone());
        path
    }
    fn discard_run(&mut self, store: &ScanStore, path: &Path) {
        let _ = store.remove_run(path);
        self.allocated.remove(path);
    }
    fn merge(
        &mut self,
        mut sources: Vec<RunCursor>,
        store: &ScanStore,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<RunCursor> {
        let mut readers = Vec::with_capacity(sources.len());
        let mut read_pos = Vec::with_capacity(sources.len());
        let mut heads = BinaryHeap::new();
        for (source, run) in sources.iter_mut().enumerate() {
            let mut reader = RunReader::open(run)?;
            if let Some((hit, bytes)) = reader.next_record(run, store, &mut self.allocated)? {
                let next_offset = run.offset + bytes;
                heads.push(Head {
                    hit,
                    source,
                    next_offset,
                    record_bytes: bytes,
                });
                read_pos.push(next_offset);
            } else {
                read_pos.push(run.offset);
            }
            readers.push(reader);
        }

        let mut output_chunks = VecDeque::new();
        let mut total_written = 0u64;
        let mut current_chunk_path = self.path(store.workspace());
        let mut writer = match File::create(&current_chunk_path) {
            Ok(file) => BufWriter::new(store.writer(file)),
            Err(error) => {
                self.discard_run(store, &current_chunk_path);
                return Err(error.into());
            }
        };
        let mut current_chunk_bytes = 0u64;
        let chunk_limit = SORT_BYTES as u64;

        let merge_result = (|| -> Result<()> {
            while let Some(Head {
                hit,
                source,
                next_offset,
                record_bytes,
            }) = heads.pop()
            {
                check(cancelled)?;
                sources[source].offset = next_offset;
                sources[source].remaining_bytes =
                    sources[source].remaining_bytes.saturating_sub(record_bytes);
                if current_chunk_bytes >= chunk_limit {
                    writer.flush()?;
                    output_chunks.push_back(current_chunk_path.clone());
                    current_chunk_path = self.path(store.workspace());
                    writer = BufWriter::new(store.writer(File::create(&current_chunk_path)?));
                    current_chunk_bytes = 0;
                }
                let written = write_match_record(&mut writer, &hit)?;
                current_chunk_bytes += written;
                total_written += written;
                let run = &mut sources[source];
                if let Some((next_hit, bytes)) =
                    readers[source].next_record(run, store, &mut self.allocated)?
                {
                    let next = run.offset + bytes;
                    read_pos[source] = next;
                    heads.push(Head {
                        hit: next_hit,
                        source,
                        next_offset: next,
                        record_bytes: bytes,
                    });
                }
            }
            writer.flush()?;
            Ok(())
        })();

        drop(readers);
        // Discard uncommitted BufWriter bytes and close the handle before
        // deleting chunk files so drop() cannot write into an unlinked file.
        drop(writer.into_parts());
        if let Err(error) = merge_result {
            self.discard_run(store, &current_chunk_path);
            for path in output_chunks {
                self.discard_run(store, &path);
            }
            for run in sources {
                for path in run.chunks {
                    self.discard_run(store, &path);
                }
            }
            return Err(error);
        }
        if current_chunk_bytes > 0 {
            output_chunks.push_back(current_chunk_path);
        } else {
            self.discard_run(store, &current_chunk_path);
        }
        for run in sources {
            for path in run.chunks {
                self.discard_run(store, &path);
            }
        }
        Ok(RunCursor {
            chunks: output_chunks,
            offset: 0,
            remaining_bytes: total_written,
        })
    }
    fn reduce_runs(
        &mut self,
        store: &ScanStore,
        remaining_raw_bytes: u64,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<()> {
        while self.runs.len() > FAN_IN {
            // Merge the smallest unread runs hierarchically, reserving remaining
            // raw match bytes so temporary merge output stays within disk budget.
            self.runs.sort_by_key(RunCursor::remaining);
            let headroom = store.remaining_budget().saturating_sub(remaining_raw_bytes);
            let max_group = FAN_IN.min(self.runs.len());
            let smallest = self.runs[0].remaining().max(1);
            let mut k = 2usize;
            let mut peak = self.runs[0]
                .max_unreclaimed_bytes()
                .saturating_add(self.runs[1].max_unreclaimed_bytes());
            if peak > headroom {
                bail!("temporary search storage budget exceeded for merge");
            }
            while k < max_group {
                let next_bytes = self.runs[k].remaining();
                if k >= 4 && next_bytes > smallest.saturating_mul(4) {
                    break;
                }
                let next_peak = peak.saturating_add(self.runs[k].max_unreclaimed_bytes());
                if next_peak > headroom {
                    break;
                }
                peak = next_peak;
                k += 1;
            }
            let group: Vec<RunCursor> = self.runs.drain(..k).collect();
            let merged = self.merge(group, store, cancelled)?;
            self.runs.push(merged);
        }
        Ok(())
    }
    fn sorted_delta(
        &mut self,
        store: &ScanStore,
        boundary: u64,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<()> {
        let mut input = File::open(store.matches_path())?;
        input.seek(SeekFrom::Start(self.boundary))?;
        let mut consumed_raw = 0u64;
        let delta_total = boundary.saturating_sub(self.boundary);
        let mut reader = BufReader::new(input.take(delta_total));
        loop {
            let mut hits = Vec::new();
            let mut bytes = 0;
            while hits.len() < SORT_ITEMS && bytes < SORT_BYTES {
                check(cancelled)?;
                let Some((hit, record_bytes)) = read_match_record(&mut reader)? else {
                    break;
                };
                consumed_raw += record_bytes;
                bytes += hit.path.as_os_str().len() + hit.normalized.len();
                hits.push(hit);
            }
            if hits.is_empty() {
                break;
            }
            hits.sort_by(RankedHit::compare);
            let path = self.path(store.workspace());
            let written = (|| -> Result<u64> {
                let mut writer = BufWriter::new(store.writer(File::create(&path)?));
                let mut total = 0u64;
                for hit in hits {
                    total += write_match_record(&mut writer, &hit)?;
                }
                writer.flush()?;
                Ok(total)
            })();
            let run_bytes = match written {
                Ok(run_bytes) => run_bytes,
                Err(error) => {
                    self.discard_run(store, &path);
                    return Err(error);
                }
            };
            self.runs.push(RunCursor::single(path, run_bytes));
            let remaining_raw = delta_total.saturating_sub(consumed_raw);
            self.reduce_runs(store, remaining_raw, cancelled)?;
        }
        Ok(())
    }
    pub fn more(
        &mut self,
        store: &ScanStore,
        displayed: &HashSet<PathBuf>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<ScanPage> {
        self.more_inner(store, Some(displayed), false, cancelled)
    }
    pub fn more_incremental(
        &mut self,
        store: &ScanStore,
        seed: Option<&HashSet<PathBuf>>,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<ScanPage> {
        self.more_inner(store, seed, true, cancelled)
    }
    fn more_inner(
        &mut self,
        store: &ScanStore,
        displayed: Option<&HashSet<PathBuf>>,
        incremental: bool,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<ScanPage> {
        if incremental {
            if let Some(seed) = displayed {
                self.seen.extend(seed.iter().cloned());
                self.seeded = true;
            }
        }
        let boundary = store.committed_boundary();
        if boundary != self.boundary {
            self.sorted_delta(store, boundary, cancelled)?;
            self.boundary = boundary;
        }
        let run_count = self.runs.len();
        let mut readers = Vec::with_capacity(run_count);
        let mut pending_counts = vec![0usize; run_count];
        let mut eof = vec![false; run_count];
        let mut heads = BinaryHeap::new();
        for (source, run) in self.runs.iter_mut().enumerate() {
            let mut reader = RunReader::open(run)?;
            if let Some((hit, bytes)) = reader.next_record(run, store, &mut self.allocated)? {
                let next_offset = run.offset + bytes;
                pending_counts[source] += 1;
                heads.push(Head {
                    hit,
                    source,
                    next_offset,
                    record_bytes: bytes,
                });
            } else {
                eof[source] = true;
            }
            readers.push(reader);
        }
        let mut hits = Vec::with_capacity(PAGE_SIZE);
        while hits.len() < PAGE_SIZE {
            check(cancelled)?;
            let Some(head) = heads.pop() else {
                break;
            };
            pending_counts[head.source] -= 1;
            self.runs[head.source].offset = head.next_offset;
            self.runs[head.source].remaining_bytes = self.runs[head.source]
                .remaining_bytes
                .saturating_sub(head.record_bytes);
            let already_displayed = if incremental {
                self.seen.contains(&head.hit.path)
            } else {
                displayed.is_some_and(|set| set.contains(&head.hit.path))
            };
            if !already_displayed {
                if incremental {
                    self.seen.insert(head.hit.path.clone());
                }
                hits.push(head.hit);
            }
            if !eof[head.source] {
                let run = &mut self.runs[head.source];
                if let Some((next_hit, bytes)) =
                    readers[head.source].next_record(run, store, &mut self.allocated)?
                {
                    let next_offset = run.offset + bytes;
                    pending_counts[head.source] += 1;
                    heads.push(Head {
                        hit: next_hit,
                        source: head.source,
                        next_offset,
                        record_bytes: bytes,
                    });
                } else {
                    eof[head.source] = true;
                }
            }
        }
        // Consume already displayed records, but leave the next unseen hit
        // unread at its run offset so the next page yields it exactly once.
        let more = loop {
            check(cancelled)?;
            let Some(head) = heads.pop() else {
                break false;
            };
            let already_displayed = if incremental {
                self.seen.contains(&head.hit.path)
            } else {
                displayed.is_some_and(|set| set.contains(&head.hit.path))
            };
            if !already_displayed {
                break true;
            }
            pending_counts[head.source] -= 1;
            self.runs[head.source].offset = head.next_offset;
            self.runs[head.source].remaining_bytes = self.runs[head.source]
                .remaining_bytes
                .saturating_sub(head.record_bytes);
            if !eof[head.source] {
                let run = &mut self.runs[head.source];
                if let Some((next_hit, bytes)) =
                    readers[head.source].next_record(run, store, &mut self.allocated)?
                {
                    let next_offset = run.offset + bytes;
                    pending_counts[head.source] += 1;
                    heads.push(Head {
                        hit: next_hit,
                        source: head.source,
                        next_offset,
                        record_bytes: bytes,
                    });
                } else {
                    eof[head.source] = true;
                }
            }
        };
        drop(readers);
        let mut index = 0;
        self.runs.retain(|run| {
            let exhausted = (eof[index] || run.is_exhausted()) && pending_counts[index] == 0;
            index += 1;
            if exhausted {
                for path in &run.chunks {
                    let _ = store.remove_run(path);
                    self.allocated.remove(path);
                }
            }
            !exhausted
        });
        let (progress, seq) = store.page_progress_with_seq(boundary, more, true);
        // An empty cursor is only final once the producer has finished and the
        // same progress snapshot confirms no newer boundary needs merging.
        if progress.finished && progress.next_cursor.is_none() {
            self.seen = HashSet::new();
        }
        Ok(ScanPage {
            hits,
            progress,
            seq,
        })
    }

    #[cfg(test)]
    pub(super) fn seen_capacity(&self) -> usize {
        self.seen.capacity()
    }

    #[cfg(test)]
    pub(super) fn run_remaining_bytes(&self) -> Vec<u64> {
        self.runs.iter().map(RunCursor::remaining).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_runs_uses_chunk_peak_instead_of_total_remaining_when_multi_chunk_runs_exceed_headroom(
    ) {
        let fixture = tempfile::tempdir().unwrap();
        let mut store = ScanStore::new(
            "item",
            anywhere_protocol::FileSearchFilter::All,
            anywhere_platform::FileSearchOptions {
                roots: vec![fixture.path().to_path_buf()],
                restrict_to_roots: true,
                ..Default::default()
            },
        )
        .unwrap();

        let mut continuous = ContinuousResults::default();
        let mut total_run_bytes = 0u64;
        // Build 17 runs. First 2 runs are 2-chunk runs (~16 KB each chunk, ~32 KB total each)
        // so sum = ~64 KB > headroom, while peak un-reclaimed chunk write is ~32 KB <= headroom.
        for run_idx in 0..=FAN_IN {
            if run_idx < 2 {
                let mut chunks = VecDeque::new();
                let mut run_bytes = 0u64;
                for chunk_idx in 0..2 {
                    let path = continuous.path(store.workspace());
                    let mut writer = BufWriter::new(store.writer(File::create(&path).unwrap()));
                    let mut chunk_bytes = 0u64;
                    for item_idx in 0..200 {
                        let seq = run_idx * 1000 + chunk_idx * 200 + item_idx;
                        let hit = store
                            .query
                            .rank(&fixture.path().join(format!("item-{seq:06}.txt")), false)
                            .unwrap();
                        chunk_bytes += write_match_record(&mut writer, &hit).unwrap();
                    }
                    writer.flush().unwrap();
                    run_bytes += chunk_bytes;
                    chunks.push_back(path);
                }
                total_run_bytes += run_bytes;
                continuous.runs.push(RunCursor {
                    chunks,
                    offset: 0,
                    remaining_bytes: run_bytes,
                });
            } else {
                let path = continuous.path(store.workspace());
                let mut writer = BufWriter::new(store.writer(File::create(&path).unwrap()));
                let mut run_bytes = 0u64;
                for item_idx in 0..500 {
                    let seq = run_idx * 1000 + item_idx;
                    let hit = store
                        .query
                        .rank(&fixture.path().join(format!("item-{seq:06}.txt")), false)
                        .unwrap();
                    run_bytes += write_match_record(&mut writer, &hit).unwrap();
                }
                writer.flush().unwrap();
                total_run_bytes += run_bytes;
                continuous.runs.push(RunCursor::single(path, run_bytes));
            }
        }

        let two_run_sum = continuous.runs[0].remaining() + continuous.runs[1].remaining();
        let two_run_peak =
            continuous.runs[0].max_unreclaimed_bytes() + continuous.runs[1].max_unreclaimed_bytes();
        assert!(two_run_sum > two_run_peak);
        let tight_headroom = two_run_peak + 1024;
        assert!(two_run_sum > tight_headroom);
        store.set_storage_budget(total_run_bytes + tight_headroom);

        continuous.reduce_runs(&store, 0, &|| false).unwrap();
        assert!(continuous.runs.len() <= FAN_IN);
        continuous.invalidate(&store);
        assert_eq!(store.storage_used(), 0);
    }
}
