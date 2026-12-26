//! Only zed-async-tar uses xattr 0.2, and only for setting attributes.
//! Preserve its no-follow behavior when unpacking symbolic links.
use rustix::fs::{XattrFlags, lsetxattr};
use std::{ffi::OsStr, io, path::Path};

pub fn set(path: impl AsRef<Path>, name: impl AsRef<OsStr>, value: &[u8]) -> io::Result<()> {
    lsetxattr(path.as_ref(), name.as_ref(), value, XattrFlags::empty())?;
    Ok(())
}
