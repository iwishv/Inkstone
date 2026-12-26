use super::*;
use std::os::windows::ffi::OsStrExt;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
}

pub(crate) fn rename_exclusive(old: &Path, dest: &Path) -> io::Result<()> {
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }
    let from = wide(old);
    let to = wide(dest);
    // MoveFileW, unlike std::fs::rename, never replaces the destination.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(crate) fn trash(_: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "请在 Windows 文件资源管理器中移到回收站",
    ))
}
