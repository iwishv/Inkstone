use std::{
    fs,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn base() -> Option<PathBuf> {
    #[cfg(feature = "layout-test")]
    if let Some(dir) = TEST_BASE.get() {
        return Some(dir.clone());
    }
    if cfg!(any(test, feature = "layout-test")) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/Inkstone/versions"),
    )
}
#[cfg(feature = "layout-test")]
pub(crate) static TEST_BASE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
// Stable directory key; verify the full original path separately.
fn bucket(base: &Path, path: &Path) -> PathBuf {
    let id = path
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    base.join(format!("{id:016x}"))
}

fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = vec![];
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if e.file_type()?.is_file() && e.file_name().to_string_lossy().parse::<u128>().is_ok() {
            files.push(e.path());
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}

fn record(base: &Path, path: &Path, old: &str) -> io::Result<()> {
    let dir = bucket(base, path);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let owner = dir.join("origin");
    if !owner.try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(path.as_os_str().as_bytes())?;
        tmp.persist_noclobber(&owner)?;
    }
    if fs::read(owner)? != path.as_os_str().as_bytes() {
        return Err(io::Error::other("版本目录冲突"));
    }
    let files = entries(&dir)?;
    if files
        .first()
        .is_some_and(|p| fs::read_to_string(p).is_ok_and(|s| s == old))
    {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(old.as_bytes())?;
    tmp.as_file().sync_all()?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    tmp.persist_noclobber(dir.join(format!("{stamp:020}")))?;
    for p in files.into_iter().skip(29) {
        let _ = fs::remove_file(p);
    }
    Ok(())
}

pub(crate) fn save(path: &Path, next: &str, baseline: Option<&str>) -> io::Result<()> {
    if let Some(base) = base()
        && crate::workspace::note(path)
        && path.try_exists()?
    {
        let target = path.canonicalize()?;
        let old = fs::read_to_string(&target)?;
        if baseline.is_some_and(|v| v != old) {
            return Err(io::Error::other("文件已在外部修改"));
        }
        if old != next {
            record(&base, &target, &old)
                .map_err(|e| io::Error::other(format!("无法保存历史版本：{e}")))?;
        }
        return crate::document::save_checked(&target, next, Some(&old));
    }
    crate::document::save_checked(path, next, baseline)
}

pub(crate) fn list(path: &Path) -> io::Result<Vec<PathBuf>> {
    let Some(base) = base() else {
        return Ok(vec![]);
    };
    let path = path.canonicalize()?;
    let dir = bucket(&base, &path);
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    if fs::read(dir.join("origin"))? != path.as_os_str().as_bytes() {
        return Err(io::Error::other("历史版本不属于当前文件"));
    }
    entries(&dir)
}

pub(crate) fn label(path: &Path) -> String {
    let n = path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .parse::<u128>()
        .unwrap_or_default();
    let secs = (n / 1_000_000_000) as libc::time_t;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r initializes the caller-owned buffer on success.
    let t = unsafe {
        if libc::localtime_r(&secs, tm.as_mut_ptr()).is_null() {
            return n.to_string();
        }
        tm.assume_init()
    };
    format!(
        "{:04}-{:02}-{:02}  {:02}:{:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::{bucket, entries, fs, record};
    #[test]
    fn private_history_retains_thirty() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let path = base.join("甲.md");
        for i in 0..32 {
            record(base, &path, &i.to_string()).unwrap();
        }
        record(base, &path, "31").unwrap();
        let files = entries(&bucket(base, &path)).unwrap();
        assert_eq!(files.len(), 30);
        assert_eq!(fs::read_to_string(&files[0]).unwrap(), "31");
        assert_eq!(fs::read_to_string(&files[29]).unwrap(), "2");
        assert_ne!(bucket(base, &path), bucket(base, &base.join("另/甲.md")));
    }
}
