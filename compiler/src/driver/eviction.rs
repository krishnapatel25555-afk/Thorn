//! Bound published Unix artifacts. Hold the directory lock only for lookup,
//! publication and collection, never while running a compiler or a program.
//! Shared entry locks keep precisely the files still in use alive.
use super::unix_cache;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const DEFAULT_BYTES: u64 = 512 * 1024 * 1024;

fn limit() -> u64 {
    std::env::var("THORN_CACHE_MAX_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_BYTES)
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Executable,
    Runtime,
}

fn runtime_file(item: &fs::DirEntry) -> bool {
    matches!(
        item.file_name().to_str(),
        Some("thorn_rt.h" | "thorn_rt.o" | "thorn_rt.h.gch")
    )
}

impl Kind {
    fn valid(self, path: &Path) -> Result<bool, String> {
        match self {
            Self::Executable => unix_cache::valid_executable(path),
            Self::Runtime => unix_cache::valid_runtime(path),
        }
    }

    fn size(self, path: &Path) -> io::Result<u64> {
        if let Self::Executable = self {
            return Ok(fs::symlink_metadata(path)?.len());
        }
        // Still account for known files in a bundle we cannot currently
        // remove. Otherwise it stays invisible after a stray file goes away.
        let mut bytes = 0u64;
        for item in fs::read_dir(path)? {
            let item = item?;
            if runtime_file(&item) {
                bytes = bytes.saturating_add(item.metadata()?.len());
            }
        }
        Ok(bytes)
    }

    fn remove(self, path: &Path) -> io::Result<()> {
        if let Self::Executable = self {
            return fs::remove_file(path);
        }
        if fs::symlink_metadata(path)?.mode() & 0o200 == 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Leave the entire bundle alone if it also contains unrelated files.
        for item in fs::read_dir(path)? {
            if !runtime_file(&item?) {
                return Err(io::Error::other("unexpected runtime file"));
            }
        }
        // Unpublish a bundle atomically so an interrupted cleanup cannot
        // leave a half-deleted runtime blocking the next build of this key.
        let retired = path.with_extension(format!("retiring-{}", std::process::id()));
        unix_cache::new_private_dir(&retired).map_err(io::Error::other)?;
        if let Err(e) = fs::rename(path, &retired) {
            let _ = fs::remove_dir(&retired);
            return Err(e);
        }
        let path = &retired;
        let pch = path.join("thorn_rt.h.gch");
        match fs::remove_file(pch) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        fs::remove_file(path.join("thorn_rt.h"))?;
        fs::remove_file(path.join("thorn_rt.o"))?;
        fs::remove_dir(path)
    }
}

fn private_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && m.uid() == unix_cache::current_uid() && m.mode() & 0o077 == 0)
}

fn lock(build: &Path) -> io::Result<File> {
    if !private_dir(build) {
        return Err(io::Error::other("invalid build cache directory"));
    }
    let guard = File::open(build)?;
    guard.lock()?;
    Ok(guard)
}

// A high-water estimate, not an index of paths. Reserve bytes before
// publishing: an interrupted rename may overcount, never undercount.
// Missing or unusable estimate? Recount, without overwriting foreign files.
struct Meter {
    file: File,
    used: u64,
}

impl Meter {
    fn open(build: &Path) -> Option<Self> {
        let path = build.join(".usage-v1");
        let m = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(path)
                    .ok()?;
                let meter = Self {
                    file,
                    used: u64::MAX,
                };
                meter.record(meter.used).ok()?;
                return Some(meter);
            }
            Err(_) => return None,
        };
        if !m.is_file()
            || m.uid() != unix_cache::current_uid()
            || m.nlink() != 1
            || m.mode() & 0o077 != 0
            || m.len() != 16
        {
            return None;
        }
        let file = OpenOptions::new().read(true).write(true).open(path).ok()?;
        let mut data = [0; 16];
        file.read_exact_at(&mut data, 0).ok()?;
        let n = u64::from_le_bytes(data[..8].try_into().unwrap());
        if data[8..] != (!n).to_le_bytes() {
            return None;
        }
        Some(Self { file, used: n })
    }

    fn record(&self, n: u64) -> io::Result<()> {
        let mut data = [0; 16];
        data[..8].copy_from_slice(&n.to_le_bytes());
        data[8..].copy_from_slice(&(!n).to_le_bytes());
        self.file.write_all_at(&data, 0)
    }
}

/// The lease follows the executable out of build_cached and is dropped only
/// after the caller finishes using its path. A runtime needs one until link.
pub(super) struct Lease {
    build: PathBuf,
    entry: File,
}

pub(super) fn acquire(
    build: &Path,
    path: &Path,
    kind: Kind,
    pending: Option<&Path>,
) -> Result<Option<Lease>, String> {
    let err = |e| format!("cannot lock build cache {}: {e}", build.display());
    let _guard = lock(build).map_err(err)?;
    // Recheck under the same lock as collection. If another publisher
    // won, never replace its inode (a reader may already have it locked).
    if !kind.valid(path)? {
        let Some(tmp) = pending else {
            return Ok(None);
        };
        let reserved = Meter::open(build).is_some_and(|meter| {
            let bytes = kind.size(tmp).unwrap_or(u64::MAX);
            meter.record(meter.used.saturating_add(bytes)).is_ok()
        });
        if !reserved {
            // A temporarily read-only meter may become writable again with
            // its old value intact. Mark it stale before publishing instead
            // of changing its permissions or dropping the build.
            let _ = unix_cache::new_private_dir(&build.join(".recount-v1"));
        }
        fs::rename(tmp, path).map_err(|e| format!("cannot publish {}: {e}", path.display()))?;
        if !kind.valid(path)? {
            return Err(format!("failed to publish {}", path.display()));
        }
    }
    let entry = File::open(path).map_err(err)?;
    entry.lock_shared().map_err(err)?;
    // Touch the directory, not the runtime header: GCC checks the header.
    let _ = entry.set_modified(SystemTime::now());
    Ok(Some(Lease {
        build: build.to_owned(),
        entry,
    }))
}

impl Drop for Lease {
    fn drop(&mut self) {
        // A long-lived 'thorn run' shouldn't block cleanup of other builds.
        // Retry over-budget sweeps at unpin, including on a plain cache hit.
        let _ = self.entry.unlock();
        let _ = collect(&self.build, limit());
    }
}

struct Candidate {
    path: PathBuf,
    kind: Kind,
    modified: SystemTime,
    bytes: u64,
}

fn inventory(
    root: &Path,
    kind: Kind,
    prefix: char,
    entries: &mut Vec<Candidate>,
) -> io::Result<()> {
    for item in fs::read_dir(root)? {
        let item = item?;
        let name = item.file_name();
        let Some(key) = name.to_str().and_then(|s| s.strip_prefix(prefix)) else {
            continue;
        };
        // Ignore C sources left for diagnostics, in-progress files, native
        // workspaces, unrelated names, and incomplete or untrusted entries.
        if key.len() != 16
            || !key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            continue;
        }
        let path = item.path();
        if kind.valid(&path) != Ok(true) {
            continue;
        }
        if let Ok(bytes) = kind.size(&path) {
            entries.push(Candidate {
                modified: item.metadata()?.modified()?,
                path,
                kind,
                bytes,
            });
        }
    }
    Ok(())
}

fn collect(build: &Path, budget: u64) -> io::Result<()> {
    let _guard = lock(build)?;
    let meter = Meter::open(build);
    let recount = build.join(".recount-v1");
    if meter
        .as_ref()
        .is_some_and(|m| m.used != u64::MAX && m.used <= budget)
        && matches!(fs::symlink_metadata(&recount), Err(e) if e.kind() == io::ErrorKind::NotFound)
    {
        return Ok(());
    }
    let mut entries = Vec::new();
    inventory(build, Kind::Executable, 't', &mut entries)?;
    // Amortize scans with headroom based on executable bytes, not a
    // potentially much larger runtime. A tiny cache may fit only one
    // runtime and a handful of programs: don't evict them all at once.
    let programs = entries.iter().fold(0u64, |n, e| n.saturating_add(e.bytes));
    let target = budget - programs.min(budget) / 10;
    let runtime = build.with_file_name("runtime-v1");
    if private_dir(&runtime) {
        inventory(&runtime, Kind::Runtime, 'r', &mut entries)?;
    }
    let mut total = entries.iter().fold(0u64, |n, e| n.saturating_add(e.bytes));
    if total > budget {
        // First reclaim anything too large to fit even on its own, then use LRU.
        entries.sort_unstable_by_key(|e| (e.bytes <= budget, e.modified));
        for e in entries {
            // Don't throw out an entire runtime just to make headroom.
            if total <= budget && total.saturating_sub(e.bytes) < target {
                break;
            }
            let Ok(file) = File::open(&e.path) else {
                continue;
            };
            if file.try_lock().is_ok() && e.kind.remove(&e.path).is_ok() {
                total -= e.bytes;
            }
        }
    }
    if let Some(meter) = meter {
        meter.record(total)?;
        if private_dir(&recount) {
            let _ = fs::remove_dir(recount);
        }
    }
    Ok(())
}
