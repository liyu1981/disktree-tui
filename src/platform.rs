use std::fs::Metadata;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::model::{NodeKind, Totals};

#[derive(Clone, Copy, Debug, Default)]
pub struct EntryMeta {
    pub kind: NodeKind,
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
    pub modified: Option<i64>,
    pub nanos: i64,
}

impl EntryMeta {
    pub fn from_metadata(metadata: &Metadata) -> Self {
        let file_type = metadata.file_type();
        let kind = if file_type.is_dir() {
            NodeKind::Directory
        } else if file_type.is_symlink() {
            NodeKind::Symlink
        } else if file_type.is_file() {
            NodeKind::File
        } else {
            NodeKind::Other
        };
        let is_file = matches!(kind, NodeKind::File);
        Self {
            kind,
            size: if is_file {
                metadata.blocks().saturating_mul(512)
            } else {
                0
            },
            apparent: if is_file { metadata.size() } else { 0 },
            files: u64::from(is_file),
            dev: metadata.dev(),
            ino: metadata.ino(),
            nlink: metadata.nlink(),
            modified: Some(metadata.mtime()),
            nanos: metadata.mtime_nsec(),
        }
    }

    pub fn totals(&self) -> Totals {
        Totals {
            size: self.size,
            apparent: self.apparent,
            files: self.files,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DiskSpace {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub used: u64,
}

pub fn disk_space(path: &Path) -> io::Result<DiskSpace> {
    let stat = rustix::fs::statvfs(path)?;
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    let total = stat.f_blocks.saturating_mul(frsize);
    let free = stat.f_bfree.saturating_mul(frsize);
    let available = stat.f_bavail.saturating_mul(frsize);
    Ok(DiskSpace {
        total,
        free,
        available,
        used: total.saturating_sub(free),
    })
}

pub fn metadata(path: &Path) -> io::Result<EntryMeta> {
    std::fs::symlink_metadata(path).map(|metadata| EntryMeta::from_metadata(&metadata))
}
