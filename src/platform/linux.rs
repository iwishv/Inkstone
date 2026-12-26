use super::*;
pub(crate) fn rename_exclusive(old: &Path, dest: &Path) -> io::Result<()> {
    use std::ffi::CString;
    let from = CString::new(old.as_os_str().as_encoded_bytes())?;
    let to = CString::new(dest.as_os_str().as_encoded_bytes())?;
    // Keep the original file if the filesystem cannot exclude collisions.
    if unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(crate) fn trash(path: &Path) -> io::Result<()> {
    let status = std::process::Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("无法移到回收站"))
    }
}
