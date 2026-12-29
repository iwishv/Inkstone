use super::*;
use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

fn directory() -> io::Result<PathBuf> {
    platform::data_path("Recovery").ok_or_else(|| io::Error::other("找不到用户目录"))
}

// Lock a separate file: atomic replacements of the draft change its inode.
struct Draft {
    path: PathBuf,
    _lock: fs::File,
}
impl Draft {
    fn create(root: &Path) -> io::Result<Self> {
        platform::private_dir(root)?;
        let file = tempfile::Builder::new()
            .prefix("note-")
            .suffix(".lock")
            .tempfile_in(root)?;
        file.as_file().try_lock()?;
        let (lock, path) = file.keep()?;
        Ok(Self {
            path: path.with_extension("json"),
            _lock: lock,
        })
    }
    fn write(&self, original: Option<&Path>, text: &str) -> io::Result<()> {
        let json = serde_json::to_string(&(original.and_then(Path::to_str), text))?;
        document::save(&self.path, &json)
    }
    fn latest(root: &Path) -> io::Result<Option<(Self, Option<PathBuf>, String)>> {
        if !root.try_exists()? {
            return Ok(None);
        }
        let mut paths = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path.extension().is_some_and(|e| e == "json")
                && entry.file_name().to_string_lossy().starts_with("note-")
            {
                paths.push((entry.metadata()?.modified()?, path));
            }
        }
        paths.sort_unstable();
        for (_, path) in paths.into_iter().rev() {
            let lock = fs::File::options()
                .read(true)
                .write(true)
                .open(path.with_extension("lock"))?;
            match lock.try_lock() {
                Ok(()) => {}
                Err(fs::TryLockError::WouldBlock) => continue,
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
            let draft = Self { path, _lock: lock };
            let (original, text): (Option<PathBuf>, String) =
                serde_json::from_slice(&fs::read(&draft.path)?)?;
            if original
                .as_ref()
                .is_some_and(|p| p.is_file() && fs::read_to_string(p).is_ok_and(|s| s == text))
            {
                fs::remove_file(&draft.path)?;
                continue;
            }
            return Ok(Some((draft, original, text)));
        }
        Ok(None)
    }
}
impl Drop for Draft {
    fn drop(&mut self) {
        if matches!(self.path.try_exists(), Ok(false)) {
            let _ = fs::remove_file(self.path.with_extension("lock"));
        }
    }
}

pub(crate) fn save_existing(path: &Path, baseline: &str, text: &str) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(io::Error::other("原文件已更改或不可写"));
    }
    crate::versions::save(path, text, Some(baseline))
}

#[derive(Default)]
pub(crate) struct Autosave {
    draft: Option<Draft>,
    timer: Option<Task<()>>,
    edited: Option<Instant>,
    checkpoint: bool,
    pub(crate) recovered: bool,
}
impl Autosave {
    pub(crate) fn pause(
        &mut self,
        path: Option<&Path>,
        text: &str,
        baseline: &str,
    ) -> io::Result<bool> {
        self.timer = None;
        if cfg!(feature = "layout-test") {
            return Ok(false);
        }
        if let Some(path) = path
            && save_existing(path, baseline, text).is_ok()
        {
            self.clear();
            return Ok(true);
        }
        self.backup(path, text)?;
        Ok(false)
    }
    pub(crate) fn clear(&mut self) {
        if let Some(d) = &self.draft {
            if let Err(e) = fs::remove_file(&d.path) {
                eprintln!("清理草稿失败：{e}");
            }
        }
        *self = Self::default();
    }
    pub(crate) fn backup(&mut self, path: Option<&Path>, text: &str) -> io::Result<()> {
        if self.draft.is_none() {
            self.draft = Some(Draft::create(&directory()?)?);
        }
        self.draft.as_ref().unwrap().write(path, text)
    }
}

impl Editor {
    pub(crate) fn track_changes(&mut self, dirty: bool, cx: &mut Context<Self>) {
        self.formulas.invalidate();
        self.tabs.invalidate_statistics();
        self.dirty = dirty || self.autosave.recovered;
        if self.embedded {
            return;
        }
        if cfg!(feature = "layout-test") {
            return;
        }
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        if !self.dirty {
            self.autosave.clear();
            return;
        }
        self.autosave.edited = Some(Instant::now());
        self.autosave.checkpoint = true;
        if self.autosave.timer.is_some() {
            return;
        }
        self.autosave.timer = Some(cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                if !editor.update(cx, |s, cx| s.save_tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn save_tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return true;
        }
        if self.autosave.checkpoint {
            let text = self.snapshot(cx);
            self.message = match self.autosave.backup(self.path.as_deref(), &text) {
                Ok(()) => {
                    self.timing.recovery_event("已备份草稿");
                    "已备份草稿".into()
                }
                Err(e) => {
                    self.timing.recovery_event("草稿备份失败");
                    format!("草稿备份失败：{e}")
                }
            };
            self.autosave.checkpoint = false;
            cx.notify();
        }
        if let Some(path) = &self.path {
            if self.pending
                || self
                    .autosave
                    .edited
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
            {
                return true;
            }
            let text = self.snapshot(cx);
            match save_existing(path, &self.saved, &text) {
                Ok(()) => {
                    self.saved = text;
                    self.dirty = false;
                    self.autosave.clear();
                    self.timing.recovery_event("已自动保存");
                    self.message = "已自动保存".into();
                }
                Err(e) => {
                    self.message = platform::hint(&format!("自动保存暂停：{e}，请按 ⌘S 保存"))
                }
            }
            cx.notify();
        }
        self.autosave.timer = None;
        false
    }

    pub(crate) fn offer_recovery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if cfg!(feature = "layout-test") {
            return;
        }
        let (draft, path, text) = match directory().and_then(|root| Draft::latest(&root)) {
            Ok(Some(found)) => found,
            Ok(None) => return,
            Err(e) => {
                self.message = format!("读取恢复草稿失败：{e}");
                return;
            }
        };
        self.pending = true;
        let name = path
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .unwrap_or("未命名笔记");
        let answer = w.prompt(
            PromptLevel::Warning,
            locale::tr("发现上次未保存的草稿"),
            Some(&format!(
                "{name} {}",
                locale::tr("将作为副本打开，不会覆盖原文件。")
            )),
            &[
                PromptButton::ok(locale::tr("恢复")),
                PromptButton::cancel(locale::tr("稍后")),
                PromptButton::new(locale::tr("丢弃草稿")),
            ],
            cx,
        );
        cx.spawn_in(w, async move |editor, cx| {
            let choice = answer.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                s.pending = false;
                match choice {
                    Ok(0) if !s.dirty => {
                        if s.path.is_some() {
                            s.new_tab(w, cx);
                        }
                        s.tabs.stats = None;
                        s.autosave.draft = Some(draft);
                        s.timing.recovery_event("已恢复草稿副本");
                        s.autosave.recovered = true;
                        s.newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
                        s.doc = text;
                        s.layout_cache = Default::default();
                        s.blocks = blocks(&s.doc);
                        s.formulas = Default::default();
                        s.history = Default::default();
                        s.live = None;
                        s.active = None;
                        s.raw = false;
                        s.span = None;
                        s.dirty = true;
                        s.message = platform::hint("草稿已恢复 · ⌘S 另存为");
                        w.focus(&s.focus);
                    }
                    Ok(2) => {
                        if let Err(e) = fs::remove_file(&draft.path) {
                            s.message = e.to_string();
                        }
                    }
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Autosave, Draft, fs, io, save_existing};
    #[test]
    fn autosave_unicode_crlf_and_conflict() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("中文 笔记.md");
        let baseline = "# 标题\r\n原文\r\n";
        let next = "# 标题\r\n新内容 🌱\r\n";
        fs::write(&path, baseline)?;
        save_existing(&path, baseline, next)?;
        assert_eq!(fs::read_to_string(&path)?, next);
        assert!(save_existing(&path, baseline, "过期写入").is_err());
        assert_eq!(fs::read_to_string(&path)?, next);
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }
    #[test]
    fn interrupted_session_and_discard() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let draft = Draft::create(root)?;
        draft.write(None, "旧内容")?;
        draft.write(None, "中文 🌱\r\n$$x$$")?;
        assert!(Draft::latest(root)?.is_none());
        drop(draft);
        let (draft, path, text) = Draft::latest(root)?.unwrap();
        assert_eq!(path, None);
        assert_eq!(text, "中文 🌱\r\n$$x$$");
        let mut state = Autosave {
            draft: Some(draft),
            ..Default::default()
        };
        state.clear();
        assert_eq!(fs::read_dir(root)?.count(), 0);
        Ok(())
    }

    #[test]
    fn crash_after_save_does_not_prompt() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("测试.md");
        fs::write(&path, "原文")?;
        Draft::create(tmp.path())?.write(Some(&path), "新文")?;
        save_existing(&path, "原文", "新文")?;
        assert_eq!(fs::read_to_string(&path)?, "新文");
        assert!(Draft::latest(tmp.path())?.is_none());
        Ok(())
    }

    #[test]
    fn external_changes_keep_the_draft() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("论文.md");
        fs::write(&path, "外部修改")?;
        Draft::create(tmp.path())?.write(Some(&path), "我的修改")?;
        assert!(save_existing(&path, "原文", "我的修改").is_err());
        assert_eq!(fs::read_to_string(&path)?, "外部修改");
        fs::remove_file(&path)?;
        assert!(save_existing(&path, "原文", "我的修改").is_err());
        assert!(!path.exists());
        let (_, original, text) = Draft::latest(tmp.path())?.unwrap();
        assert_eq!(original, Some(path));
        assert_eq!(text, "我的修改");
        Ok(())
    }
}
