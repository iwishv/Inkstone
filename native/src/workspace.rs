use objc2_foundation::{NSFileManager, NSURL};
use std::{
    collections::HashSet,
    ffi::CString,
    fs, io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Tree {
    pub root: PathBuf,
    pub selected: PathBuf,
    pub expanded: HashSet<PathBuf>,
    pub rows: Vec<(PathBuf, bool, usize)>,
}
pub fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
pub fn note(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("md" | "markdown" | "txt")
    )
}
fn settings() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/Inkstone/last-folder"),
    )
}
impl Tree {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let root = path.canonicalize()?;
        let mut tree = Tree {
            selected: root.clone(),
            root,
            ..Self::default()
        };
        tree.refresh()?;
        Ok(tree)
    }
    pub fn restore() -> Option<Self> {
        let bytes = fs::read(settings()?).ok()?;
        Self::open(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))).ok()
    }
    pub fn remember(&self) -> io::Result<()> {
        let path = settings().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, self.root.as_os_str().as_bytes())
    }
    pub fn refresh(&mut self) -> io::Result<()> {
        let mut rows = Vec::new();
        let mut stack = vec![(self.root.clone(), true, 0usize)];
        while let Some((p, dir, depth)) = stack.pop() {
            if depth > 0 {
                rows.push((p.clone(), dir, depth - 1));
            }
            if !dir || (depth > 0 && !self.expanded.contains(&p)) {
                continue;
            }
            let mut children = Vec::new();
            for entry in fs::read_dir(&p)? {
                let item = entry?;
                let ty = item.file_type()?;
                if item.file_name().as_bytes().starts_with(b".") {
                    continue;
                }
                if ty.is_dir() || (ty.is_file() && note(&item.path())) {
                    children.push((item.path(), ty.is_dir(), depth + 1));
                }
            }
            children.sort_by_cached_key(|(path, dir, _)| (!*dir, label(path).to_lowercase()));
            stack.extend(children.into_iter().rev());
        }
        self.rows = rows;
        if !self.selected.exists() {
            self.selected = self.root.clone();
        }
        Ok(())
    }
    pub fn parent(&self) -> PathBuf {
        if self.selected.is_dir() {
            self.selected.clone()
        } else {
            self.selected.parent().unwrap_or(&self.root).to_owned()
        }
    }
    pub fn verify(&self, p: &Path) -> io::Result<()> {
        if !p.starts_with(&self.root) || p.canonicalize()? != p {
            return Err(io::Error::other("路径已变化，请刷新目录"));
        }
        Ok(())
    }
    pub fn create(&self, parent: &Path, name: &str, folder: bool) -> io::Result<PathBuf> {
        self.verify(parent)?;
        let path = destination(parent, name, folder)?;
        if folder {
            fs::create_dir(&path)?
        } else {
            fs::File::create_new(&path)?;
        }
        Ok(path)
    }
    pub fn rename(&self, old: &Path, name: &str) -> io::Result<PathBuf> {
        self.verify(old)?;
        if old == self.root {
            return Err(io::Error::other("不能改名工作区根目录"));
        }
        let dest = destination(old.parent().unwrap(), name, old.is_dir())?;
        if dest != old {
            let from = CString::new(old.as_os_str().as_bytes())?;
            let to = CString::new(dest.as_os_str().as_bytes())?;
            // Both C strings remain live; RENAME_EXCL atomically rejects collisions.
            if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(dest)
    }
    pub fn trash(&self, path: &Path) -> io::Result<()> {
        self.verify(path)?;
        if path == self.root {
            return Err(io::Error::other("不能删除工作区根目录"));
        }
        let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidInput)?;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| io::Error::other(e.to_string()))
    }
}
fn destination(parent: &Path, name: &str, folder: bool) -> io::Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('.') || name.contains(['/', ':', '\0', '\n', '\r']) {
        return Err(io::Error::other("请输入有效的单个名称，不要包含路径"));
    }
    let mut p = parent.join(name);
    if !folder {
        if p.extension().is_none() {
            p.set_extension("md");
        }
        if !note(&p) {
            return Err(io::Error::other("仅支持 .md、.markdown 和 .txt"));
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_workflow() -> io::Result<()> {
        let root = std::env::temp_dir()
            .canonicalize()?
            .join(format!("inkstone-workspace-test-{}", std::process::id()));
        fs::create_dir(&root)?;
        let mut t = Tree::open(root.clone())?;
        let folder = t.create(&root, "笔记", true)?;
        let a = t.create(&folder, "测试", false)?;
        fs::write(&a, "原始内容")?;
        let b = t.create(&folder, "B.txt", false)?;
        assert_eq!(a.extension().unwrap(), "md");
        assert!(t.create(&folder, "测试", false).is_err());
        assert!(t.create(&folder, "../outside", true).is_err());
        assert!(t.rename(&b, "测试.md").is_err());
        assert_eq!(fs::read_to_string(&a)?, "原始内容");
        t.refresh()?;
        assert_eq!(t.rows.len(), 1);
        t.expanded.insert(folder.clone());
        t.refresh()?;
        assert_eq!(t.rows.len(), 3);
        let renamed = t.rename(&a, "新名字")?;
        assert_eq!(fs::read_to_string(&renamed)?, "原始内容");
        assert!(t.trash(&root).is_err());
        t.expanded.clear();
        t.refresh()?;
        assert_eq!(t.rows.len(), 1);
        fs::remove_file(renamed)?;
        fs::remove_file(b)?;
        fs::remove_dir(folder)?;
        fs::remove_dir(root)
    }
}
