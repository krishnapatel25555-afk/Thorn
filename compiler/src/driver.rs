//! Turning generated C into an executable: finding a C compiler, caching builds, running them.

#[cfg(unix)]
use std::collections::hash_map::DefaultHasher;
#[cfg(unix)]
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// A C compiler command, e.g. `["clang"]` or `["python", "-m", "ziglang", "cc"]`.
#[derive(Clone, Debug)]
pub struct CCompiler {
    pub argv: Vec<String>,
}

/// Flags every C build passes after the optimization level; part of the build cache key.
/// `-ffp-contract=off` makes each float operation round on its own, as `float` (64-bit IEEE) and
/// Rust and Python do: otherwise clang, the default C compiler on macOS, fuses `a*b+c` into one
/// rounding on machines with fused multiply-add, so results would depend on the machine.
const CC_FLAGS: [&str; 3] = ["-std=gnu11", "-w", "-ffp-contract=off"];

impl CCompiler {
    /// `$THORN_CC` (split on spaces), else clang / gcc / cc on PATH, else Zig's bundled clang
    /// installed with `pip install ziglang`.
    pub fn find() -> Result<CCompiler, String> {
        if let Ok(cc) = std::env::var("THORN_CC") {
            let argv: Vec<String> = cc.split_whitespace().map(String::from).collect();
            if !argv.is_empty() {
                return Ok(CCompiler { argv });
            }
        }
        for cand in ["clang", "gcc", "cc"] {
            if works(&[cand, "--version"]) {
                return Ok(CCompiler {
                    argv: vec![cand.into()],
                });
            }
        }
        for py in ["python", "python3", "py"] {
            if works(&[py, "-m", "ziglang", "version"]) {
                return Ok(CCompiler {
                    argv: vec![py.into(), "-m".into(), "ziglang".into(), "cc".into()],
                });
            }
        }
        if works(&["zig", "version"]) {
            return Ok(CCompiler {
                argv: vec!["zig".into(), "cc".into()],
            });
        }
        Err("no C compiler found. Install clang or gcc, or run `pip install ziglang`, or set THORN_CC".into())
    }

    pub fn compile(&self, c_file: &Path, exe: &Path, opt: &str) -> Result<(), String> {
        let mut cmd = Command::new(&self.argv[0]);
        cmd.args(&self.argv[1..])
            .arg(opt)
            .args(CC_FLAGS)
            .arg("-o")
            .arg(exe)
            .arg(c_file);
        if !cfg!(windows) {
            cmd.arg("-lm");
        }
        let out = cmd.output().map_err(|e| {
            format!(
                "failed to run the C compiler `{}`: {e}",
                self.argv.join(" ")
            )
        })?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "internal error: the generated C did not compile (please report this)\n{}",
                msg.chars().take(4000).collect::<String>()
            ));
        }
        Ok(())
    }
}

fn works(argv: &[&str]) -> bool {
    Command::new(argv[0])
        .args(&argv[1..])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Keep a checked absolute executable path (and, on platforms without cache
/// validation, the private build directory) alive for the caller's whole use.
pub struct BuildArtifact {
    path: PathBuf,
    #[cfg(windows)]
    _workspace: windows_workspace::Workspace,
}

impl AsRef<Path> for BuildArtifact {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for BuildArtifact {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl std::ops::Deref for BuildArtifact {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

fn checked_absolute(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Err("build cache location must be an absolute path".into())
    }
}

#[cfg(unix)]
fn cache_dir() -> Result<PathBuf, String> {
    let override_dir = std::env::var_os("THORN_CACHE").filter(|p| !p.is_empty());
    let root = if let Some(path) = override_dir {
        checked_absolute(std::path::absolute(path).map_err(|e| e.to_string())?)?
    } else {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|p| Path::new(p).is_absolute())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|p| Path::new(p).is_absolute())
                    .map(|p| PathBuf::from(p).join(".cache"))
            })
            .ok_or("no absolute per-user cache location; set HOME or THORN_CACHE")?;
        base.join("thorn")
    };
    unix_cache::directory(&root.join("build-v2"))
}

/// Build into a private workspace. Cached results are used only where ownership
/// and access checks are implemented by this driver.
#[cfg(unix)]
pub fn build_cached(c_source: &str, cc: &CCompiler, opt: &str) -> Result<BuildArtifact, String> {
    let mut h = DefaultHasher::new();
    c_source.hash(&mut h);
    opt.hash(&mut h);
    CC_FLAGS.hash(&mut h);
    cc.argv.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let dir = cache_dir()?;
    let exe = dir.join(format!("t{key}"));
    if unix_cache::valid_executable(&exe)? {
        return Ok(BuildArtifact { path: exe });
    }
    // Build under names unique to this attempt; never publish a partial file.
    static ATTEMPT: AtomicU64 = AtomicU64::new(0);
    let tag = format!(
        "t{key}-{}-{}",
        std::process::id(),
        ATTEMPT.fetch_add(1, Ordering::Relaxed)
    );
    let c_file = dir.join(format!("{tag}.c"));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&c_file)
        .map_err(|e| format!("cannot create {}: {e}", c_file.display()))?;
    use std::io::Write;
    file.write_all(c_source.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", c_file.display()))?;
    drop(file);
    let partial = dir.join(format!("{tag}.exe"));
    // Preserve generated C on an unsuccessful Unix build, for diagnosis.
    cc.compile(&c_file, &partial, opt)?;
    let _ = std::fs::remove_file(&c_file);
    // The C compiler creates the executable with the caller's umask, which may allow group
    // writes (umask 002). Only this user can reach the private directory, so tighten the mode
    // before the ownership and permission check instead of rejecting every new build.
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("cannot set permissions on {}: {e}", partial.display()))?;
    }
    if !unix_cache::valid_executable(&partial)? {
        return Err("C compiler did not produce a runnable file".into());
    }
    let moved = std::fs::rename(&partial, &exe);
    if moved.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    if !unix_cache::valid_executable(&exe)? {
        return Err(format!("cannot move the build into {}", exe.display()));
    }
    Ok(BuildArtifact { path: exe })
}

#[cfg(unix)]
mod unix_cache {
    use std::fs;
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::path::{Path, PathBuf};

    extern "C" {
        fn geteuid() -> u32;
    }

    fn current_uid() -> u32 {
        // POSIX effective UID; the result identifies the owner of new files.
        unsafe { geteuid() }
    }

    fn allowed_parent(path: &Path, uid: u32) -> Result<(), String> {
        let m = fs::symlink_metadata(path)
            .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?;
        let mode = m.mode();
        // A user cannot unlink a root/user-owned child of a trusted sticky parent.
        if !m.is_dir()
            || (m.uid() != uid && m.uid() != 0)
            || (mode & 0o022 != 0 && mode & 0o1000 == 0)
        {
            return Err(format!(
                "build cache has an untrusted parent directory: {}",
                path.display()
            ));
        }
        Ok(())
    }

    fn private_directory(path: &Path) -> Result<PathBuf, String> {
        let uid = current_uid();
        if let Ok(real) = fs::canonicalize(path) {
            for parent in real.ancestors() {
                allowed_parent(parent, uid)?;
            }
            return Ok(real);
        }
        // Resolve and validate each existing ancestor before creating anything.
        let parent = path.parent().ok_or("missing cache parent")?;
        let component = path.file_name().ok_or("missing cache directory name")?;
        let real = private_directory(parent)?.join(component);
        match fs::DirBuilder::new().mode(0o700).create(&real) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(format!(
                    "cannot create cache directory {}: {e}",
                    real.display()
                ))
            }
        }
        allowed_parent(&real, uid)?;
        Ok(real)
    }

    pub fn directory(path: &Path) -> Result<PathBuf, String> {
        // Resolve a platform alias such as macOS /var before checking the real chain,
        // but do not follow a symlink at the executable-cache directory itself.
        let parent = private_directory(path.parent().ok_or("missing cache parent")?)?;
        let leaf = parent.join(path.file_name().ok_or("missing cache directory name")?);
        match fs::DirBuilder::new().mode(0o700).create(&leaf) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(format!(
                    "cannot create cache directory {}: {e}",
                    leaf.display()
                ))
            }
        }
        let m = fs::symlink_metadata(&leaf)
            .map_err(|e| format!("cannot inspect {}: {e}", leaf.display()))?;
        if !m.is_dir() || m.uid() != current_uid() || m.mode() & 0o077 != 0 {
            return Err(format!(
                "build cache directory must be private and owned by the current user: {}",
                leaf.display()
            ));
        }
        super::checked_absolute(leaf)
    }

    pub fn valid_executable(path: &Path) -> Result<bool, String> {
        let m = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(format!("cannot inspect {}: {e}", path.display())),
        };
        if !m.is_file()
            || m.uid() != current_uid()
            || m.nlink() != 1
            || m.mode() & 0o6022 != 0
            || m.mode() & 0o100 == 0
        {
            return Err(format!("unusable build cache file: {}", path.display()));
        }
        Ok(true)
    }
}

#[cfg(windows)]
pub fn build_cached(c_source: &str, cc: &CCompiler, opt: &str) -> Result<BuildArtifact, String> {
    let workspace = windows_workspace::Workspace::new()?;
    let c_file = workspace.0.join("program.c");
    let exe = workspace.0.join("program.exe");
    std::fs::write(&c_file, c_source)
        .map_err(|e| format!("cannot write {}: {e}", c_file.display()))?;
    cc.compile(&c_file, &exe, opt)?;
    if !exe.is_file() {
        return Err("C compiler did not produce a runnable file".into());
    }
    Ok(BuildArtifact {
        path: checked_absolute(exe)?,
        _workspace: workspace,
    })
}

#[cfg(windows)]
mod windows_workspace {
    use super::{AtomicU64, Ordering, Path, PathBuf};
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct Guid {
        a: u32,
        b: u16,
        c: u16,
        d: [u8; 8],
    }
    const LOCAL_APP_DATA: Guid = Guid {
        a: 0xf1b32785,
        b: 0x6fba,
        c: 0x4fcf,
        d: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
    };

    const PROFILE: Guid = Guid {
        a: 0x5e6c858f,
        b: 0x0e22,
        c: 0x4760,
        d: [0x9a, 0xfe, 0xea, 0x33, 0x17, 0xb6, 0x71, 0x73],
    };

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit_handle: i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            id: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut c_void);
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            descriptor: *mut *mut c_void,
            size: *mut u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateDirectoryW(path: *const u16, attributes: *const SecurityAttributes) -> i32;
        fn LocalFree(p: *mut c_void) -> *mut c_void;
    }

    fn known_folder(folder: &Guid) -> Result<PathBuf, String> {
        use std::os::windows::ffi::OsStringExt;
        let mut path = ptr::null_mut();
        // Ask Windows for the current token's per-user folder, rather than trusting
        // TEMP, LOCALAPPDATA, or a user-selected shared cache on this platform.
        let status = unsafe { SHGetKnownFolderPath(folder, 0, ptr::null_mut(), &mut path) };
        if status < 0 || path.is_null() {
            if !path.is_null() {
                unsafe { CoTaskMemFree(path.cast()) };
            }
            return Err(format!(
                "cannot find the Windows per-user build folder: {status:#x}"
            ));
        }
        // On success the API returns a NUL-terminated buffer owned by CoTaskMemFree.
        let result = unsafe {
            let mut len = 0;
            while *path.add(len) != 0 {
                len += 1;
            }
            let value = std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len));
            CoTaskMemFree(path.cast());
            PathBuf::from(value)
        };
        super::checked_absolute(result)
    }

    fn create_private(path: &Path) -> io::Result<()> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // Protected DACL: only the owner, SYSTEM and administrators. Propagate
        // to compiler inputs and output; do not inherit broader parent permissions.
        let acl: Vec<u16> = "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = ptr::null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                acl.as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let attrs = SecurityAttributes {
                length: std::mem::size_of::<SecurityAttributes>() as u32,
                descriptor,
                inherit_handle: 0,
            };
            let ok = CreateDirectoryW(path.as_ptr(), &attrs);
            let result = if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            };
            LocalFree(descriptor);
            result
        }
    }

    pub(super) struct Workspace(pub(super) PathBuf);

    impl Workspace {
        pub(super) fn new() -> Result<Self, String> {
            let root = known_folder(&LOCAL_APP_DATA)?;
            let root = std::fs::canonicalize(&root)
                .map_err(|e| format!("cannot resolve Windows per-user build folder: {e}"))?;
            let profile = std::fs::canonicalize(known_folder(&PROFILE)?)
                .map_err(|e| format!("cannot resolve Windows user profile: {e}"))?;
            use std::path::{Component, Prefix};
            // Don't build on shared or redirected folders outside the local profile.
            if !matches!(profile.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
                || !root.starts_with(&profile)
                || root == profile
            {
                return Err("Windows build directory must be inside the local user profile".into());
            }
            static ATTEMPT: AtomicU64 = AtomicU64::new(0);
            for _ in 0..128 {
                let path = root.join(format!(
                    "thorn-build-{}-{}",
                    std::process::id(),
                    ATTEMPT.fetch_add(1, Ordering::Relaxed)
                ));
                match create_private(&path) {
                    Ok(()) => return Ok(Self(path)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("cannot create private build directory: {e}")),
                }
            }
            Err("could not allocate a fresh private build directory".into())
        }
    }

    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(not(any(unix, windows)))]
pub fn build_cached(_: &str, _: &CCompiler, _: &str) -> Result<BuildArtifact, String> {
    Err("secure native build workspace is not supported on this platform".into())
}
