use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(windows)]
pub(crate) use windows::*;

// Prefer the new prefix without breaking existing PDF, TeX and Codex setups.
pub(crate) fn runtime_var(key: &str) -> Option<std::ffi::OsString> {
    env::var_os(format!("MOYINK_{key}")).or_else(|| env::var_os(format!("INKSTONE_{key}")))
}

// Keep one stable data root across the rename, including recovery and authentication.
pub(crate) fn data_path(name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = env::home_dir()?.join("Library/Application Support/Inkstone");
    #[cfg(windows)]
    let base = absolute_var("APPDATA")
        .or_else(|| env::home_dir().map(|p| p.join("AppData/Roaming")))?
        .join("Inkstone");
    #[cfg(target_os = "linux")]
    let base = absolute_var("XDG_DATA_HOME")
        .or_else(|| env::home_dir().map(|p| p.join(".local/share")))?
        .join("inkstone");
    Some(base.join(name))
}

#[cfg(not(target_os = "macos"))]
fn absolute_var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub(crate) fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(path)
}

#[cfg(unix)]
pub(crate) fn decode_path(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into())
}
#[cfg(windows)]
pub(crate) fn decode_path(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(unix)]
pub(crate) const CURL: &str = "/usr/bin/curl";
#[cfg(windows)]
pub(crate) const CURL: &str = "curl.exe";

pub(crate) fn hint(text: &str) -> String {
    if cfg!(target_os = "macos") {
        text.to_string()
    } else {
        text.replace("⌘ ⇧ ", "Ctrl+Shift+")
            .replace("⌘", "Ctrl+")
            .replace("⇧", "Shift+")
    }
}
pub(crate) fn relative_name(name: &str) -> String {
    if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_directory_and_unicode_paths() {
        let path = data_path("测试/笔记.md").unwrap();
        assert!(path.is_absolute());
        assert_eq!(
            decode_path(path.as_os_str().as_encoded_bytes().to_vec()),
            Some(path)
        );
        assert_eq!(
            relative_name(Path::new("论文").join("第一篇.md").to_str().unwrap()),
            "论文/第一篇.md"
        );
    }
    #[test]
    fn native_hints() {
        assert_eq!(
            hint("⌘⇧I"),
            if cfg!(target_os = "macos") {
                "⌘⇧I"
            } else {
                "Ctrl+Shift+I"
            }
        );
    }
}
