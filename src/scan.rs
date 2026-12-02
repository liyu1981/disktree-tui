use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};

use crate::index::{Index, NewNode};
use crate::model::{Category, NodeKind, classify};
use crate::platform::EntryMeta;

#[derive(Clone, Debug)]
pub struct ScanIssue {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanPhase {
    Walking,
    Reducing,
    Done,
    Cancelled,
    Failed,
}

impl ScanPhase {
    pub fn as_u8(self) -> u8 {
        match self {
            ScanPhase::Walking => 0,
            ScanPhase::Reducing => 1,
            ScanPhase::Done => 2,
            ScanPhase::Cancelled => 3,
            ScanPhase::Failed => 4,
        }
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => ScanPhase::Walking,
            1 => ScanPhase::Reducing,
            2 => ScanPhase::Done,
            3 => ScanPhase::Cancelled,
            _ => ScanPhase::Failed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScanPhase::Walking => "Scanning",
            ScanPhase::Reducing => "Reducing",
            ScanPhase::Done => "Done",
            ScanPhase::Cancelled => "Cancelled",
            ScanPhase::Failed => "Failed",
        }
    }
}

pub struct ScanProgress {
    pub dirs_done: AtomicU64,
    pub dirs_queued: AtomicU64,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    pub phase: AtomicU8,
    pub cancelled: AtomicBool,
    started: Instant,
    current: Mutex<String>,
}

impl ScanProgress {
    pub fn new() -> Self {
        Self {
            dirs_done: AtomicU64::new(0),
            dirs_queued: AtomicU64::new(0),
            files: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            phase: AtomicU8::new(ScanPhase::Walking.as_u8()),
            cancelled: AtomicBool::new(false),
            started: Instant::now(),
            current: Mutex::new(String::new()),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> ProgressSnapshot {
        let dirs_done = self.dirs_done.load(Ordering::Relaxed);
        let dirs_queued = self.dirs_queued.load(Ordering::Relaxed);
        let phase = ScanPhase::from_u8(self.phase.load(Ordering::Relaxed));
        let known = dirs_done.saturating_add(dirs_queued);
        let percent = if phase == ScanPhase::Done {
            Some(100)
        } else {
            dirs_done
                .saturating_mul(100)
                .checked_div(known)
                .map(|p| p.min(99) as u8)
        };
        ProgressSnapshot {
            dirs_done,
            dirs_queued,
            files: self.files.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            elapsed: self.started.elapsed(),
            current: self.current.lock().map(|s| s.clone()).unwrap_or_default(),
            percent,
            phase,
            cancelled: self.cancelled.load(Ordering::Relaxed),
        }
    }
}

impl Default for ScanProgress {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct ProgressSnapshot {
    pub dirs_done: u64,
    pub dirs_queued: u64,
    pub files: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed: Duration,
    pub current: String,
    pub percent: Option<u8>,
    pub phase: ScanPhase,
    pub cancelled: bool,
}

pub struct ScanOptions {
    pub threads: usize,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            threads: thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(1)
                .min(4),
        }
    }
}

pub struct ScanResult {
    pub index: Index,
    pub issues: Vec<ScanIssue>,
    pub error_count: u64,
    pub skipped_mounts: u64,
    pub elapsed: Duration,
    /// Time spent walking the tree, before the bottom-up reduction.
    pub walk_elapsed: Duration,
    /// Time spent reducing subtree totals (SQLite), zero if cancelled.
    pub reduce_elapsed: Duration,
    pub cancelled: bool,
}

/// Rows buffered in the reducer before a single insert transaction is committed.
const INSERT_BATCH: usize = 8192;

struct WorkItem {
    id: i64,
    path: PathBuf,
}

struct Entry {
    name: String,
    meta: EntryMeta,
    descend: bool,
}

struct Batch {
    parent: i64,
    path: PathBuf,
    entries: Vec<Entry>,
    issues: Vec<ScanIssue>,
}

pub fn scan(
    root: impl AsRef<Path>,
    options: ScanOptions,
    progress: Arc<ScanProgress>,
) -> Result<ScanResult> {
    let started = Instant::now();
    let root = absolute(root.as_ref())?;
    let root_meta =
        fs::symlink_metadata(&root).with_context(|| format!("cannot read {}", root.display()))?;
    if root_meta.file_type().is_symlink() {
        bail!("scan root is a symbolic link: {}", root.display());
    }
    if !root_meta.is_dir() {
        bail!("scan root is not a directory: {}", root.display());
    }
    let root_meta = EntryMeta::from_metadata(&root_meta);

    let mut index = Index::create_temp()?;
    index.insert_nodes(&[NewNode {
        id: 0,
        parent: None,
        name: root.display().to_string(),
        kind: NodeKind::Directory,
        device: root_meta.dev,
        inode: root_meta.ino,
        modified: root_meta.modified,
        nanos: root_meta.nanos,
        size: 0,
        apparent: 0,
        files: 0,
        category: Category::Other,
    }])?;

    let threads = options.threads.max(1);
    let (work_tx, work_rx) = unbounded::<WorkItem>();
    let (result_tx, result_rx) = bounded::<Batch>(threads * 2);
    let root_dev = root_meta.dev;

    let mut handles = Vec::with_capacity(threads);
    for _ in 0..threads {
        let work_rx = work_rx.clone();
        let result_tx = result_tx.clone();
        let progress = Arc::clone(&progress);
        handles.push(thread::spawn(move || {
            worker(work_rx, result_tx, root_dev, progress);
        }));
    }
    drop(result_tx);
    drop(work_rx);

    progress.dirs_queued.fetch_add(1, Ordering::Relaxed);
    work_tx.send(WorkItem {
        id: 0,
        path: root.clone(),
    })?;

    let mut pending = 1usize;
    let mut pending_rows: Vec<NewNode> = Vec::with_capacity(INSERT_BATCH);
    let mut next_id = 1i64;
    let mut seen_hardlinks: HashSet<(u64, u64)> = HashSet::new();
    let mut issues = Vec::new();
    let mut error_count = 0u64;
    let mut skipped_mounts = 0u64;
    let mut cancelled = false;

    while pending > 0 {
        if progress.is_cancelled() {
            cancelled = true;
            break;
        }
        let batch = match result_rx.recv_timeout(Duration::from_secs(300)) {
            Ok(batch) => batch,
            Err(_) => {
                if progress.is_cancelled() {
                    cancelled = true;
                    break;
                }
                bail!("scanner workers stopped unexpectedly");
            }
        };
        pending -= 1;
        progress.dirs_done.fetch_add(1, Ordering::Relaxed);

        for issue in batch.issues {
            error_count = error_count.saturating_add(1);
            if issues.len() < 100 {
                issues.push(issue);
            }
        }

        let mut new_nodes = Vec::with_capacity(batch.entries.len());
        for entry in batch.entries {
            let id = next_id;
            next_id += 1;
            let mut size = entry.meta.size;
            let mut apparent = entry.meta.apparent;
            if entry.meta.kind == NodeKind::File
                && entry.meta.nlink > 1
                && !seen_hardlinks.insert((entry.meta.dev, entry.meta.ino))
            {
                size = 0;
                apparent = 0;
            }
            if entry.meta.kind == NodeKind::Directory && !entry.descend {
                skipped_mounts = skipped_mounts.saturating_add(1);
            }
            let path = batch.path.join(&entry.name);
            let category = classify(&path);
            new_nodes.push(NewNode {
                id,
                parent: Some(batch.parent),
                name: entry.name,
                kind: entry.meta.kind,
                device: entry.meta.dev,
                inode: entry.meta.ino,
                modified: entry.meta.modified,
                nanos: entry.meta.nanos,
                size,
                apparent,
                files: entry.meta.files,
                category,
            });
            if entry.descend {
                progress.dirs_queued.fetch_add(1, Ordering::Relaxed);
                work_tx.send(WorkItem {
                    id,
                    path: path.clone(),
                })?;
                pending += 1;
            }
            progress
                .files
                .fetch_add(entry.meta.files, Ordering::Relaxed);
            progress.bytes.fetch_add(size, Ordering::Relaxed);
        }

        pending_rows.append(&mut new_nodes);
        if pending_rows.len() >= INSERT_BATCH {
            index.insert_batch(&pending_rows)?;
            pending_rows.clear();
        }
        progress.errors.store(error_count, Ordering::Relaxed);
        if let Ok(mut current) = progress.current.lock() {
            *current = batch.path.display().to_string();
        }
    }

    if !cancelled && !pending_rows.is_empty() {
        index.insert_batch(&pending_rows)?;
        pending_rows.clear();
    }

    drop(result_rx);
    drop(work_tx);
    for handle in handles {
        let _ = handle.join();
    }

    if cancelled {
        progress
            .phase
            .store(ScanPhase::Cancelled.as_u8(), Ordering::Relaxed);
        let elapsed = started.elapsed();
        return Ok(ScanResult {
            index,
            issues,
            error_count,
            skipped_mounts,
            elapsed,
            walk_elapsed: elapsed,
            reduce_elapsed: Duration::ZERO,
            cancelled: true,
        });
    }

    let walk_elapsed = started.elapsed();
    progress
        .phase
        .store(ScanPhase::Reducing.as_u8(), Ordering::Relaxed);
    let reduce_started = Instant::now();
    index.reduce()?;
    index.finalize()?;
    let reduce_elapsed = reduce_started.elapsed();
    progress
        .phase
        .store(ScanPhase::Done.as_u8(), Ordering::Relaxed);

    Ok(ScanResult {
        index,
        issues,
        error_count,
        skipped_mounts,
        elapsed: started.elapsed(),
        walk_elapsed,
        reduce_elapsed,
        cancelled: false,
    })
}

fn worker(
    work_rx: Receiver<WorkItem>,
    result_tx: Sender<Batch>,
    root_dev: u64,
    progress: Arc<ScanProgress>,
) {
    while let Ok(item) = work_rx.recv() {
        if progress.is_cancelled() {
            break;
        }
        let mut entries = Vec::new();
        let mut issues = Vec::new();
        match fs::read_dir(&item.path) {
            Ok(read_dir) => {
                for entry in read_dir {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(error) => {
                            issues.push(ScanIssue {
                                path: item.path.clone(),
                                message: error.to_string(),
                            });
                            continue;
                        }
                    };
                    let path = entry.path();
                    let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                        issues.push(ScanIssue {
                            path: path.clone(),
                            message: "name is not valid UTF-8".to_string(),
                        });
                        continue;
                    };
                    match fs::symlink_metadata(&path) {
                        Ok(metadata) => {
                            let meta = EntryMeta::from_metadata(&metadata);
                            let descend = meta.kind == NodeKind::Directory && meta.dev == root_dev;
                            entries.push(Entry {
                                name,
                                meta,
                                descend,
                            });
                        }
                        Err(error) => issues.push(ScanIssue {
                            path,
                            message: error.to_string(),
                        }),
                    }
                }
            }
            Err(error) => issues.push(ScanIssue {
                path: item.path.clone(),
                message: error.to_string(),
            }),
        }
        if result_tx
            .send(Batch {
                parent: item.id,
                path: item.path,
                entries,
                issues,
            })
            .is_err()
        {
            break;
        }
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    let cwd = std::env::current_dir().context("read current directory")?;
    Ok(cwd.join(path))
}

pub fn scan_summary(result: &ScanResult) -> String {
    let root = result.index.root().ok();
    let mut out = String::new();
    if let Some(root) = root {
        out.push_str(&format!(
            "{}: {} on disk, {} apparent, {} files\n",
            root.name,
            crate::model::format_bytes(root.size),
            crate::model::format_bytes(root.apparent),
            crate::model::format_count(root.files),
        ));
    }
    out.push_str(&format!(
        "{} folders, {} errors, {} skipped mounts, {:.2}s (walk {:.2}s, reduce {:.2}s){}\n",
        result.index.directory_count().unwrap_or(0),
        result.error_count,
        result.skipped_mounts,
        result.elapsed.as_secs_f64(),
        result.walk_elapsed.as_secs_f64(),
        result.reduce_elapsed.as_secs_f64(),
        if result.cancelled { ", cancelled" } else { "" },
    ));
    for issue in &result.issues {
        out.push_str(&format!("  {}: {}\n", issue.path.display(), issue.message));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn scan_fixture(root: &Path) -> ScanResult {
        scan(
            root,
            ScanOptions { threads: 2 },
            Arc::new(ScanProgress::new()),
        )
        .unwrap()
    }

    #[test]
    fn scans_files_dirs_and_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("a")).unwrap();
        fs::write(root.join("a/one.txt"), b"hello").unwrap();
        fs::write(root.join("two.bin"), vec![0u8; 4096]).unwrap();
        symlink(root.join("a"), root.join("link")).unwrap();

        let result = scan_fixture(root);
        let root_node = result.index.root().unwrap();
        assert!(root_node.files >= 2);
        assert!(root_node.size >= 4096);
        let children = result
            .index
            .children_page(
                0,
                crate::model::Sort::Metric,
                crate::model::Metric::Disk,
                0,
                10,
                None,
                true,
                false,
            )
            .unwrap();
        let link = children.iter().find(|node| node.name == "link").unwrap();
        assert_eq!(link.size, 0);
        assert_eq!(link.files, 0);
    }

    #[test]
    fn hardlinks_count_bytes_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let a = root.join("a");
        fs::write(&a, vec![0u8; 8192]).unwrap();
        fs::hard_link(&a, root.join("b")).unwrap();

        let result = scan_fixture(root);
        let root_node = result.index.root().unwrap();
        assert_eq!(root_node.files, 2);
        assert!(root_node.size <= 8192);
    }

    #[test]
    fn records_non_utf8_and_unreadable() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        // APFS/HFS+ reject non-UTF-8 names with EILSEQ, so this file may not be creatable on
        // macOS. Record whether it exists and adjust the expected error floor.
        let bad = root.join(OsString::from_vec(vec![b'x', 0xff]));
        let created_bad = fs::write(&bad, b"x").is_ok();
        let unreadable = root.join("unreadable");
        fs::create_dir(&unreadable).unwrap();
        fs::write(unreadable.join("inside"), b"x").unwrap();
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

        let result = scan_fixture(root);
        let expected_floor = if created_bad { 2 } else { 1 };
        assert!(
            result.error_count >= expected_floor,
            "errors: {} (created_bad: {created_bad})",
            result.error_count
        );
        assert!(!result.issues.is_empty());
        fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn cancellation_is_reported() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("file"), b"x").unwrap();
        let progress = Arc::new(ScanProgress::new());
        progress.cancel();
        let result = scan(
            temp.path(),
            ScanOptions { threads: 1 },
            Arc::clone(&progress),
        )
        .unwrap();
        assert!(result.cancelled);
    }

    #[test]
    fn sparse_file_has_small_allocated_size() {
        use std::io::{Seek, SeekFrom, Write};

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("sparse");
        let mut file = fs::File::create(&path).unwrap();
        file.seek(SeekFrom::Start(8 * 1024 * 1024)).unwrap();
        file.write_all(b"x").unwrap();
        drop(file);

        let result = scan_fixture(temp.path());
        let root = result.index.root().unwrap();
        assert!(root.apparent >= 8 * 1024 * 1024);
        // APFS volumes (and some CI scratch disks) may allocate the full range for a file
        // written past a hole, so `st_blocks` can equal the apparent size. Only assert the
        // sparse behaviour where the filesystem is known to punch holes.
        #[cfg(not(target_os = "macos"))]
        assert!(root.size < root.apparent);
    }

    #[test]
    fn rejects_symlink_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("real");
        fs::create_dir(&root).unwrap();
        let link = temp.path().join("link");
        symlink(&root, &link).unwrap();
        let result = scan(
            &link,
            ScanOptions { threads: 1 },
            Arc::new(ScanProgress::new()),
        );
        assert!(result.is_err());
    }
}
