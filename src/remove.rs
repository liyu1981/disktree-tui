//! Safe removal: validation, Trash, permanent deletion and Empty Trash.
//!
//! Nothing in this module trusts the index alone. Every item is validated against the live
//! filesystem immediately before it is touched, permanent deletion is fd-relative and never follows
//! symlinks, and every directory is re-checked against the scan device so a deletion can never cross
//! a mount point.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, TryRecvError};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat};

/// Identity captured at scan time. Removal refuses if the live entry no longer matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime: i64,
    pub nanos: i64,
    pub is_dir: bool,
    pub nlink: u64,
}

impl Identity {
    pub fn from_metadata(metadata: &fs::Metadata) -> Self {
        Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
            size: metadata.size(),
            mtime: metadata.mtime(),
            nanos: metadata.mtime_nsec(),
            is_dir: metadata.is_dir(),
            nlink: metadata.nlink(),
        }
    }

    pub fn from_stat(stat: &Stat) -> Self {
        #[cfg(target_os = "macos")]
        {
            let dev = stat.st_dev as u64;
            let ino = stat.st_ino;
            let nlink = stat.st_nlink as u64;
            let nanos = stat.st_mtime_nsec;
            let is_dir = FileType::from_raw_mode(stat.st_mode as _) == FileType::Directory;
            Self {
                dev,
                ino,
                size: stat.st_size as u64,
                mtime: stat.st_mtime,
                nanos,
                is_dir,
                nlink,
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let is_dir = FileType::from_raw_mode(stat.st_mode as _) == FileType::Directory;
            Self {
                dev: stat.st_dev,
                ino: stat.st_ino,
                size: stat.st_size as u64,
                mtime: stat.st_mtime,
                nanos: stat.st_mtime_nsec as i64,
                is_dir,
                nlink: stat.st_nlink,
            }
        }
    }

    fn lstat(path: &Path) -> io::Result<Self> {
        fs::symlink_metadata(path).map(|metadata| Self::from_metadata(&metadata))
    }

    /// Live identity of a path, following no symlinks. Used by the app before starting a removal.
    pub fn lstat_path(path: &Path) -> io::Result<Self> {
        Self::lstat(path)
    }
}

/// One item to remove, with the identity it had when the scan ran.
#[derive(Clone, Debug)]
pub struct RemovalItem {
    pub node_id: i64,
    pub path: PathBuf,
    pub identity: Identity,
    pub size: u64,
    pub files: u64,
    pub is_dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalMode {
    Trash,
    Permanent,
}

impl RemovalMode {
    pub fn label(self) -> &'static str {
        match self {
            RemovalMode::Trash => "Moving to Trash",
            RemovalMode::Permanent => "Deleting permanently",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RemovalError {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct RemovalReport {
    pub mode: Option<RemovalMode>,
    pub removed: Vec<PathBuf>,
    pub removed_files: u64,
    pub removed_bytes: u64,
    pub errors: Vec<RemovalError>,
    pub elapsed: Duration,
    pub cancelled_before_start: bool,
}

impl RemovalReport {
    pub fn removed_count(&self) -> usize {
        self.removed.len()
    }

    pub fn failed_count(&self) -> usize {
        self.errors.len()
    }

    pub fn is_complete(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Validate every item before anything is touched.
///
/// Rules (see `docs/architecture.md` §7.2):
/// 1. the path must still exist and match the scanned identity (device, inode, size, mtime, kind);
/// 2. no item may be the scan root, outside the root, or overlap another item;
/// 3. every ancestor from the root down to the item's parent must be a real directory on the root
///    device (so a symlink swap cannot redirect the deletion);
/// 4. permanent deletion refuses items on another device.
pub fn validate(
    root: &Path,
    root_device: u64,
    items: &[RemovalItem],
    mode: RemovalMode,
) -> Result<()> {
    if items.is_empty() {
        bail!("Nothing to remove.");
    }
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot resolve scan root {}", root.display()))?;
    // Item paths come from the scan and may use a different alias for the same directory
    // (macOS reports `/var/...` while `canonicalize` yields `/private/var/...`). Compare in
    // canonical form so the containment and ancestor checks stay correct on both platforms.
    let canonical: Vec<PathBuf> = items
        .iter()
        .map(|item| canonical_item_path(&item.path))
        .collect();
    for (index, item) in items.iter().enumerate() {
        let path = &canonical[index];
        if item.node_id == 0 || path == &root {
            bail!("The scan root cannot be removed.");
        }
        if !path.starts_with(&root) {
            bail!(
                "{} is outside the scan root {}.",
                item.path.display(),
                root.display()
            );
        }
        for other in canonical.iter().skip(index + 1) {
            if path.starts_with(other) || other.starts_with(path) {
                bail!(
                    "Overlapping selection: {} and {}.",
                    item.path.display(),
                    other.display()
                );
            }
        }
        if mode == RemovalMode::Permanent && item.identity.dev != root_device {
            bail!(
                "{} is on another filesystem; permanent deletion never crosses mount points.",
                item.path.display()
            );
        }
        validate_ancestors(&root, root_device, path)?;
        let live = Identity::lstat(path)
            .with_context(|| format!("cannot stat {}", item.path.display()))?;
        if !same_entry(&item.identity, &live) {
            bail!("Selection changed since scan: {}.", item.path.display());
        }
        if live.is_dir != item.is_dir {
            bail!(
                "Selection changed since scan: {} is no longer a {}.",
                item.path.display(),
                if item.is_dir { "folder" } else { "file" }
            );
        }
    }
    Ok(())
}

/// Compare the stable parts of an identity.
///
/// Regular files must match size and timestamps; directories may legitimately change (another
/// process writing inside) without being a different directory, so device, inode and kind suffice
/// there; the recursive walk re-checks every child it visits anyway.
fn same_entry(expected: &Identity, live: &Identity) -> bool {
    if expected.dev != live.dev || expected.ino != live.ino || expected.is_dir != live.is_dir {
        return false;
    }
    if expected.is_dir {
        return true;
    }
    expected.size == live.size && expected.mtime == live.mtime && expected.nanos == live.nanos
}

/// Canonicalize an item's parent directory and re-attach its name without resolving the item
/// itself. This maps `/var/...` to `/private/var/...` on macOS while leaving symlink items
/// (which must be removed, not followed) intact.
fn canonical_item_path(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => match parent.canonicalize() {
            Ok(canonical) => canonical.join(name),
            Err(_) => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

fn validate_ancestors(root: &Path, root_device: u64, path: &Path) -> Result<()> {
    let parent = path.parent().unwrap_or(root);
    for ancestor in root.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if ancestor == root {
            continue;
        }
        if !parent.starts_with(ancestor) {
            continue;
        }
        let metadata = fs::symlink_metadata(ancestor)
            .with_context(|| format!("cannot stat {}", ancestor.display()))?;
        if metadata.file_type().is_symlink() {
            bail!(
                "{} is a symbolic link; refusing to remove through it.",
                ancestor.display()
            );
        }
        if !metadata.is_dir() {
            bail!("{} is not a directory.", ancestor.display());
        }
        if metadata.dev() != root_device {
            bail!("{} is on another filesystem.", ancestor.display());
        }
    }
    Ok(())
}

pub struct RemovalProgress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub items: AtomicU64,
    pub cancelled: AtomicBool,
    started: Instant,
    current: std::sync::Mutex<String>,
}

impl Default for RemovalProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl RemovalProgress {
    pub fn new() -> Self {
        Self {
            files: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            items: AtomicU64::new(0),
            cancelled: AtomicBool::new(false),
            started: Instant::now(),
            current: std::sync::Mutex::new(String::new()),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> RemovalSnapshot {
        RemovalSnapshot {
            files: self.files.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            items: self.items.load(Ordering::Relaxed),
            current: self
                .current
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default(),
            elapsed: self.started.elapsed(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RemovalSnapshot {
    pub files: u64,
    pub bytes: u64,
    pub items: u64,
    pub current: String,
    pub elapsed: Duration,
}

pub struct RemovalHandle {
    pub progress: Arc<RemovalProgress>,
    rx: Receiver<RemovalReport>,
    _join: thread::JoinHandle<()>,
}

impl RemovalHandle {
    pub fn poll(&self) -> Option<RemovalReport> {
        match self.rx.try_recv() {
            Ok(report) => Some(report),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }
}

/// Start a removal on a worker thread.
pub fn start(
    root: PathBuf,
    root_device: u64,
    items: Vec<RemovalItem>,
    mode: RemovalMode,
) -> RemovalHandle {
    let progress = Arc::new(RemovalProgress::new());
    let (tx, rx) = crossbeam_channel::bounded(1);
    let thread_progress = Arc::clone(&progress);
    let join = thread::spawn(move || {
        let report = run(&root, root_device, &items, mode, &thread_progress);
        let _ = tx.send(report);
    });
    RemovalHandle {
        progress,
        rx,
        _join: join,
    }
}

pub fn run(
    root: &Path,
    root_device: u64,
    items: &[RemovalItem],
    mode: RemovalMode,
    progress: &RemovalProgress,
) -> RemovalReport {
    let started = Instant::now();
    let mut report = RemovalReport {
        mode: Some(mode),
        ..Default::default()
    };
    if let Err(error) = validate(root, root_device, items, mode) {
        report.errors.push(RemovalError {
            path: root.to_path_buf(),
            message: error.to_string(),
        });
        report.elapsed = started.elapsed();
        return report;
    }
    for item in items {
        if progress.cancelled.load(Ordering::Relaxed) {
            report.cancelled_before_start = true;
            break;
        }
        if let Ok(mut current) = progress.current.lock() {
            *current = item.path.display().to_string();
        }
        let outcome = match mode {
            RemovalMode::Trash => trash_path(&item.path).map(|()| Measure::default()),
            RemovalMode::Permanent => {
                delete_tree(&item.path, root_device, progress, &mut report.errors)
            }
        };
        match outcome {
            Ok(measured) => {
                report.removed.push(item.path.clone());
                report.removed_files = report.removed_files.saturating_add(measured.files.max(
                    if mode == RemovalMode::Trash {
                        item.files
                    } else {
                        0
                    },
                ));
                report.removed_bytes =
                    report
                        .removed_bytes
                        .saturating_add(if mode == RemovalMode::Trash {
                            item.size
                        } else {
                            measured.bytes
                        });
                progress.items.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => report.errors.push(RemovalError {
                path: item.path.clone(),
                message: error.to_string(),
            }),
        }
    }
    report.elapsed = started.elapsed();
    report
}

fn trash_path(path: &Path) -> Result<()> {
    trash::delete(path).map_err(|error| anyhow::anyhow!("{error}"))
}

#[derive(Clone, Copy, Debug, Default)]
struct Measure {
    files: u64,
    bytes: u64,
}

/// Recursively delete `path` without following symlinks or crossing devices.
fn delete_tree(
    path: &Path,
    expected_dev: u64,
    progress: &RemovalProgress,
    errors: &mut Vec<RemovalError>,
) -> Result<Measure> {
    let parent = path
        .parent()
        .with_context(|| format!("{} has no parent", path.display()))?;
    let name = path
        .file_name()
        .with_context(|| format!("{} has no file name", path.display()))?;
    let parent_fd = open_dir(parent)?;
    let mut measure = Measure::default();
    let result = {
        let name = CString::new(name.as_bytes()).context("path contains NUL bytes")?;
        let stat = rustix::fs::statat(&parent_fd, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        let identity = Identity::from_stat(&stat);
        if identity.dev != expected_dev {
            bail!(
                "{} is on another filesystem; refusing to cross mount points.",
                path.display()
            );
        }
        if identity.is_dir {
            delete_dir_entries(
                &parent_fd,
                &name,
                expected_dev,
                progress,
                &mut measure,
                errors,
            )?;
            rustix::fs::unlinkat(&parent_fd, name.as_c_str(), AtFlags::REMOVEDIR)?;
        } else {
            let size = identity.size;
            rustix::fs::unlinkat(&parent_fd, name.as_c_str(), AtFlags::empty())?;
            measure.files = measure.files.saturating_add(1);
            measure.bytes = measure.bytes.saturating_add(size);
            progress.files.fetch_add(1, Ordering::Relaxed);
            progress.bytes.fetch_add(size, Ordering::Relaxed);
        }
        Ok::<(), anyhow::Error>(())
    };
    result.map(|()| measure)
}

fn delete_dir_entries(
    parent: &std::os::fd::OwnedFd,
    name: &CString,
    expected_dev: u64,
    progress: &RemovalProgress,
    measure: &mut Measure,
    errors: &mut Vec<RemovalError>,
) -> Result<()> {
    let fd = rustix::fs::openat(
        parent,
        name.as_c_str(),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("cannot open directory {:?}", name))?;
    let stat = rustix::fs::fstat(&fd)?;
    if stat.st_dev as u64 != expected_dev {
        bail!("directory changed device while deleting");
    }
    // Read the full entry list before unlinking anything: POSIX leaves `readdir` undefined when a
    // directory is modified while it is being read.
    let mut dir = Dir::read_from(&fd)?;
    let mut entries: Vec<(Vec<u8>, bool)> = Vec::new();
    for entry in dir.by_ref() {
        let entry = entry?;
        let raw = entry.file_name().to_bytes();
        if raw == b"." || raw == b".." {
            continue;
        }
        let stat = rustix::fs::statat(&fd, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW)?;
        let is_dir = FileType::from_raw_mode(stat.st_mode as _) == FileType::Directory;
        if is_dir && stat.st_dev as u64 != expected_dev {
            // Keep the directory itself but do not descend into another filesystem.
            let mut path = PathBuf::from(name.to_string_lossy().as_ref());
            path.push(String::from_utf8_lossy(raw).as_ref());
            errors.push(RemovalError {
                path,
                message: "directory is on another filesystem; skipped".to_string(),
            });
            continue;
        }
        entries.push((raw.to_vec(), is_dir));
    }
    drop(dir);
    for (raw, is_dir) in &entries {
        if progress.cancelled.load(Ordering::Relaxed) {
            bail!("removal cancelled");
        }
        let child = CString::new(raw.as_slice()).context("path contains NUL bytes")?;
        if *is_dir {
            delete_dir_entries(&fd, &child, expected_dev, progress, measure, errors)?;
            rustix::fs::unlinkat(&fd, child.as_c_str(), AtFlags::REMOVEDIR)?;
        } else {
            let stat = rustix::fs::statat(&fd, child.as_c_str(), AtFlags::SYMLINK_NOFOLLOW)?;
            let size = if FileType::from_raw_mode(stat.st_mode as _) == FileType::RegularFile {
                stat.st_size as u64
            } else {
                0
            };
            rustix::fs::unlinkat(&fd, child.as_c_str(), AtFlags::empty())?;
            measure.files = measure.files.saturating_add(1);
            measure.bytes = measure.bytes.saturating_add(size);
            progress.files.fetch_add(1, Ordering::Relaxed);
            progress.bytes.fetch_add(size, Ordering::Relaxed);
        }
    }
    Ok(())
}

fn open_dir(path: &Path) -> Result<std::os::fd::OwnedFd> {
    rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("cannot open {}", path.display()))
}

/// One item in the system Trash, shown in the Trash dialog.
#[derive(Clone, Debug)]
pub struct TrashEntry {
    pub name: String,
    /// Where the item lived before it was trashed, when the platform reports it.
    pub original: Option<PathBuf>,
    /// Best-effort bytes on disk (0 when unknown, e.g. a folder of unknown size).
    pub size: u64,
    pub is_dir: bool,
}

/// What is currently in the user's Trash: the entries plus a rolled-up size.
#[derive(Clone, Debug, Default)]
pub struct TrashSummary {
    pub items: usize,
    pub entries: Vec<TrashEntry>,
    pub total_size: u64,
}

/// Linux: list and purge the user's Trash. macOS: read `~/.Trash` and ask Finder to empty it.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn trash_summary() -> Result<TrashSummary> {
    let items = trash::os_limited::list().context("list Trash")?;
    let mut entries = Vec::with_capacity(items.len());
    let mut total_size = 0u64;
    for item in &items {
        let (size, is_dir) = match trash::os_limited::metadata(item) {
            Ok(meta) => match meta.size {
                trash::TrashItemSize::Bytes(bytes) => (bytes, false),
                trash::TrashItemSize::Entries(_) => (0, true),
            },
            Err(_) => (0, false),
        };
        total_size = total_size.saturating_add(size);
        entries.push(TrashEntry {
            name: item.name.to_string_lossy().to_string(),
            original: Some(item.original_path()),
            size,
            is_dir,
        });
    }
    entries.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    Ok(TrashSummary {
        items: entries.len(),
        entries,
        total_size,
    })
}

#[cfg(target_os = "macos")]
pub fn trash_summary() -> Result<TrashSummary> {
    let trash_dir = dirs_trash()?;
    let mut entries = Vec::new();
    let mut total_size = 0u64;
    if let Ok(read) = fs::read_dir(&trash_dir) {
        for entry in read.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = trash_path_size(&path);
            total_size = total_size.saturating_add(size);
            entries.push(TrashEntry {
                name: entry.file_name().to_string_lossy().to_string(),
                original: None,
                size,
                is_dir,
            });
        }
    }
    entries.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    Ok(TrashSummary {
        items: entries.len(),
        entries,
        total_size,
    })
}

/// Bytes on disk for a path, walking directories without following symlinks.
#[cfg(target_os = "macos")]
fn trash_path_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        return 0;
    }
    if file_type.is_dir() {
        let mut total = 0u64;
        if let Ok(read) = fs::read_dir(path) {
            for entry in read.flatten() {
                total = total.saturating_add(trash_path_size(&entry.path()));
            }
        }
        total
    } else {
        meta.blocks().saturating_mul(512)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn empty_trash() -> Result<()> {
    let items = trash::os_limited::list().context("list Trash")?;
    if items.is_empty() {
        return Ok(());
    }
    trash::os_limited::purge_all(items).context("empty Trash")
}

#[cfg(target_os = "macos")]
pub fn empty_trash() -> Result<()> {
    let status = std::process::Command::new("osascript")
        .arg("-e")
        .arg("tell application \"Finder\" to empty trash")
        .status()
        .context("run osascript")?;
    if !status.success() {
        bail!("Finder could not empty the Trash");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn dirs_trash() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".Trash"))
}

/// Rough "trash does not free space" hint used by the UI.
pub fn trash_note() -> &'static str {
    "Moving to Trash does not free space until the Trash is emptied."
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn item_for(path: &Path) -> RemovalItem {
        let metadata = fs::symlink_metadata(path).unwrap();
        RemovalItem {
            node_id: 7,
            path: path.to_path_buf(),
            identity: Identity::from_metadata(&metadata),
            size: metadata.size(),
            files: 1,
            is_dir: metadata.is_dir(),
        }
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/one.txt"), b"hello").unwrap();
        fs::write(root.join("a/b/two.txt"), b"world").unwrap();
        (dir, root)
    }

    fn root_device(root: &Path) -> u64 {
        fs::metadata(root).unwrap().dev()
    }

    #[test]
    fn permanent_delete_removes_tree() {
        let (_dir, root) = fixture();
        let target = root.join("a");
        let item = item_for(&target);
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(report.is_complete(), "{:?}", report.errors);
        assert!(!target.exists());
        assert_eq!(report.removed_files, 2);
        assert!(report.removed_bytes >= 10);
    }

    #[test]
    fn permanent_delete_refuses_changed_file() {
        let (_dir, root) = fixture();
        let target = root.join("a/one.txt");
        let mut item = item_for(&target);
        item.identity.size = 999;
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(!report.is_complete());
        assert!(target.exists());
    }

    #[test]
    fn permanent_delete_refuses_root() {
        let (_dir, root) = fixture();
        let mut item = item_for(&root);
        item.node_id = 0;
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(!report.is_complete());
        assert!(root.exists());
    }

    #[test]
    fn permanent_delete_refuses_overlap() {
        let (_dir, root) = fixture();
        let items = vec![item_for(&root.join("a")), item_for(&root.join("a/one.txt"))];
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &items,
            RemovalMode::Permanent,
            &progress,
        );
        assert!(!report.is_complete());
        assert!(root.join("a").exists());
    }

    #[test]
    fn permanent_delete_does_not_follow_symlinks() {
        let (dir, root) = fixture();
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, b"keep me").unwrap();
        symlink(&outside, root.join("a/link")).unwrap();
        let item = item_for(&root.join("a"));
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(report.is_complete(), "{:?}", report.errors);
        assert!(outside.exists());
        assert!(!root.join("a").exists());
    }

    #[test]
    fn permanent_delete_refuses_symlinked_ancestor() {
        let (dir, root) = fixture();
        let real = dir.path().join("real");
        fs::create_dir_all(real.join("inner")).unwrap();
        fs::write(real.join("inner/file"), b"x").unwrap();
        // Replace root/a with a symlink to a directory outside the root.
        fs::remove_dir_all(root.join("a")).unwrap();
        symlink(&real, root.join("a")).unwrap();
        let item = item_for(&root.join("a/inner"));
        let progress = RemovalProgress::new();
        let report = run(
            &root,
            root_device(&root),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(!report.is_complete());
        assert!(real.join("inner/file").exists());
    }

    #[test]
    fn validation_rejects_outside_root() {
        let (_dir, root) = fixture();
        let outside = root.parent().unwrap().join("elsewhere");
        fs::write(&outside, b"x").unwrap();
        let items = vec![item_for(&outside)];
        let result = validate(&root, root_device(&root), &items, RemovalMode::Permanent);
        assert!(result.is_err());
        fs::remove_file(&outside).unwrap();
    }

    /// macOS reports temp paths as `/var/...` but `canonicalize` yields `/private/var/...`, so the
    /// scan-time item paths and the canonicalized root use different aliases. Validate and delete
    /// must still accept items reached through an intermediate symlinked ancestor.
    #[test]
    fn removal_through_symlinked_ancestor_alias() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        let sub = real.join("sub");
        fs::create_dir_all(sub.join("a/b")).unwrap();
        fs::write(sub.join("a/one.txt"), b"hello").unwrap();
        // `link` aliases `real`; the scan root and item paths go through `link`, while
        // canonicalization resolves it to `real`.
        let link = dir.path().join("link");
        symlink(&real, &link).unwrap();
        let root_arg = link.join("sub");
        let target = root_arg.join("a");
        let item = item_for(&target);
        let progress = RemovalProgress::new();
        let report = run(
            &root_arg,
            root_device(&real),
            &[item],
            RemovalMode::Permanent,
            &progress,
        );
        assert!(report.is_complete(), "{:?}", report.errors);
        assert!(!target.exists());
    }
}
