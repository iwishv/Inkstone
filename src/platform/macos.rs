use super::*;
use objc2_foundation::{NSFileManager, NSURL};
pub(crate) fn rename_exclusive(old: &Path, dest: &Path) -> io::Result<()> {
    use std::ffi::CString;
    let from = CString::new(old.as_os_str().as_encoded_bytes())?;
    let to = CString::new(dest.as_os_str().as_encoded_bytes())?;
    // Both C strings remain live; RENAME_EXCL atomically rejects collisions.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(crate) fn trash(path: &Path) -> io::Result<()> {
    let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidInput)?;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| io::Error::other(e.to_string()))
}
