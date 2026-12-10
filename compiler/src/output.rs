//! Check existing output file identities, not just path spellings: a hard link,
//! symbolic link or a different spelling of a path may still name an input.
use std::{fs, io, io::Write, path::Path};
use thorn::diag::Source;

// Open without truncating, inspect the actual file, and only then write to that
// very handle. A path checked before a C build is not a guarantee at copy time.
fn with_output(
    src: &Source,
    out: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), String> {
    let err = |e| format!("error: cannot write {}: {e}", out.display());
    let mut dst = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(out)
        .map_err(err)?;
    let output = identity(&dst, out).map_err(err)?;
    for file in src.files() {
        let path = file.disk_path.as_path();
        let input = fs::File::open(path)
            .and_then(|file| identity(&file, path))
            .map_err(|e| format!("error: cannot inspect input {}: {e}", path.display()))?;
        if output == input {
            return Err(format!(
                "error: output {} is input {}; pass -o with a different output path",
                out.display(),
                file.path
            ));
        }
    }
    write(&mut dst).map_err(err)
}

fn truncate_regular(dst: &fs::File) -> io::Result<()> {
    if dst.metadata()?.is_file() {
        dst.set_len(0)?;
    }
    Ok(())
}

pub fn write_c(src: &Source, out: &Path, c: &str) -> Result<(), String> {
    with_output(src, out, |dst| {
        truncate_regular(dst)?;
        dst.write_all(c.as_bytes())
    })
}

pub fn copy_executable(src: &Source, out: &Path, exe: &Path) -> Result<(), String> {
    with_output(src, out, |dst| {
        let mut bin = fs::File::open(exe)?;
        // -o can already name the cached executable itself.
        if identity(&bin, exe)? == identity(dst, out)? {
            return Ok(());
        }
        truncate_regular(dst)?;
        io::copy(&mut bin, dst)?;
        if dst.metadata()?.is_file() {
            dst.set_permissions(bin.metadata()?.permissions())?;
        }
        Ok(())
    })
}

#[cfg(unix)]
fn identity(file: &fs::File, _path: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    Ok((m.dev(), m.ino()))
}

// Windows' std MetadataExt file_index and volume_serial_number are unstable
// on the minimum Rust version. Ask the file system for the corresponding ID.
#[cfg(windows)]
fn identity(file: &fs::File, _path: &Path) -> io::Result<(u64, u64)> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        file_times: [u32; 6],
        volume_serial: u32,
        file_size: [u32; 2],
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(handle: *mut c_void, info: *mut Info) -> i32;
    }
    let mut info = Info::default();
    // SAFETY: file owns the live handle; Info has BY_HANDLE_FILE_INFORMATION's
    // layout and is writable for the duration of this synchronous call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        u64::from(info.volume_serial),
        (u64::from(info.index_high) << 32) | u64::from(info.index_low),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_file: &fs::File, path: &Path) -> io::Result<std::path::PathBuf> {
    fs::canonicalize(path)
}
