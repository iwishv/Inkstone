use super::*;
use crate::locale::tr;
use sha2::{Digest, Sha256};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Layout {
    root: Option<PathBuf>,
    tabs: Vec<Location>,
    active: PathBuf,
    visible: bool,
    outline: bool,
    sizes: ui::panels::Sizes,
    split: Option<(PathBuf, bool, Option<usize>, f32)>,
}
const BUSY: &str = "请先保存全部标签并完成当前编辑";
const INVALID: &str = "快照不可用，未更改当前工作区";
impl Editor {
    fn checkpoint_path(&self) -> Option<PathBuf> {
        let root = self.tree.as_ref().map(|t| &t.root);
        let key = Sha256::digest(serde_json::to_vec(&root).ok()?);
        platform::data_path("snapshots").map(|p| p.join(format!("{key:x}.json")))
    }
    fn checkpoint_ready(&self, cx: &App) -> bool {
        !self.pending
            && !self.busy
            && !self.raw
            && !self.dirty
            && !self.tabs.has_dirty()
            && !self.ai_open()
            && self.reader.is_none()
            && !self.live.as_ref().is_some_and(|l| l.marked.is_some())
            && self.snapshot_if_changed(cx, &self.saved).is_none()
            && self
                .split
                .as_ref()
                .is_none_or(|p| p.pane.read(cx).checkpoint(cx).is_some())
    }
    pub(super) fn capture_layout(&self, cx: &App) -> Result<Layout, &'static str> {
        if !self.checkpoint_ready(cx) {
            return Err(BUSY);
        }
        let (tabs, active, _, visible, outline) = self.session(cx);
        if tabs.len() != self.tabs.parked.len() + 1 {
            return Err(BUSY);
        }
        let split = self.split.as_ref().and_then(|p| {
            let (path, caret, y) = p.pane.read(cx).checkpoint(cx)?;
            Some((path, p.below, caret, y))
        });
        Ok(Layout {
            root: self.tree.as_ref().map(|t| t.root.clone()),
            tabs,
            active: active.ok_or(BUSY)?,
            visible,
            outline,
            sizes: self.panels.snapshot_sizes(),
            split,
        })
    }
    #[cfg(feature = "layout-test")]
    pub(super) fn resume_layout(
        &mut self,
        s: Layout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let files = Self::load_notes(&s, self.open_paths())?;
        self.apply_layout(s, files, w, cx)
    }
    fn open_paths(&self) -> std::collections::BTreeSet<PathBuf> {
        self.path
            .iter()
            .chain(self.tabs.parked.iter().filter_map(|t| t.path.as_ref()))
            .cloned()
            .collect()
    }
    fn load_notes(
        s: &Layout,
        open: std::collections::BTreeSet<PathBuf>,
    ) -> Result<std::collections::BTreeMap<PathBuf, String>, &'static str> {
        let mut files = std::collections::BTreeMap::new();
        for Location(p, ..) in &s.tabs {
            if !p.is_absolute() || !workspace::note(p) || !p.is_file() {
                return Err(INVALID);
            }
            if !open.contains(p) {
                files.insert(p.clone(), fs::read_to_string(p).map_err(|_| INVALID)?);
            }
        }
        Ok(files)
    }
    fn apply_layout(
        &mut self,
        s: Layout,
        mut files: std::collections::BTreeMap<PathBuf, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !self.checkpoint_ready(cx) {
            return Err(BUSY);
        }
        if s.root.as_ref() != self.tree.as_ref().map(|t| &t.root) {
            return Err(INVALID);
        }
        let index = s.tabs.iter().position(|l| l.0 == s.active).ok_or(INVALID)?;
        let split = if let Some((ref path, below, caret, y)) = s.split {
            Some((
                s.tabs.iter().position(|l| l.0 == *path).ok_or(INVALID)?,
                below,
                caret,
                y,
            ))
        } else {
            None
        };
        // Preflight before touching any live buffer. Never reload an open tab
        // from disk: its editor identity and undo stack must survive.
        let mut fresh = std::collections::BTreeMap::new();
        for Location(p, ..) in &s.tabs {
            if !p.is_absolute() || !workspace::note(p) || fresh.contains_key(p) {
                return Err(INVALID);
            }
            let open = self.path.as_ref() == Some(p)
                || self.tabs.parked.iter().any(|t| t.path.as_ref() == Some(p));
            fresh.insert(
                p.clone(),
                if open {
                    None
                } else {
                    let text = files.remove(p).ok_or(INVALID)?;
                    Some(Tab {
                        path: Some(p.clone()),
                        saved: text.clone(),
                        text,
                        ..Default::default()
                    })
                },
            );
        }
        let count = s.tabs.iter().take_while(|t| t.3).count();
        if !(self.tabs.welcome && self.path.is_none()) && !self.park(cx) {
            return Err(BUSY);
        }
        let mut extra = take(&mut self.tabs.parked);
        let mut extra_pins = self.tabs.pinned.min(extra.len());
        for Location(p, cursor, scroll, _, reading) in s.tabs {
            let mut tab = fresh.remove(&p).flatten().unwrap_or_else(|| {
                let i = extra
                    .iter()
                    .position(|t| t.path.as_ref() == Some(&p))
                    .unwrap();
                if i < extra_pins {
                    extra_pins -= 1;
                }
                extra.remove(i)
            });
            tab.cursor = cursor;
            tab.scroll = scroll;
            tab.reading = reading;
            self.tabs.parked.push(tab);
        }
        self.tabs
            .parked
            .splice(count..count, extra.drain(..extra_pins));
        self.tabs.parked.extend(extra);
        self.tabs.pinned = count + extra_pins;
        let shift = |i: usize| if i >= count { i + extra_pins } else { i };
        self.tabs.recent_view = false;
        self.split = None;
        self.activate(shift(index), w, cx);
        self.panels.resume_sizes(s.sizes);
        if let Some((i, below, caret, y)) = split {
            self.open_split(Some(shift(i)), usize::from(below), w, cx);
            if let Some(p) = &self.split {
                p.pane
                    .update(cx, |pane, cx| pane.resume_position(caret, y, w, cx));
            }
        }
        self.visible = s.visible;
        self.nav.links_open = false;
        self.tools.outline = s.outline;
        w.focus(&self.focus);
        cx.notify();
        Ok(())
    }
    pub(crate) fn checkpoint_action(
        &mut self,
        restore: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| {
            let path = self.checkpoint_path().ok_or(INVALID)?;
            if restore {
                if !self.checkpoint_ready(cx) {
                    return Err(BUSY);
                }
                let open = self.open_paths();
                let task = cx.background_executor().spawn(async move {
                    let data = fs::read(path).map_err(|_| INVALID)?;
                    let layout: Layout = serde_json::from_slice(&data).map_err(|_| INVALID)?;
                    let files = Self::load_notes(&layout, open)?;
                    Ok((layout, files))
                });
                cx.spawn_in(w, async move |editor, cx| {
                    let loaded: Result<_, &'static str> = task.await;
                    let _ = editor.update_in(cx, |s, w, cx| {
                        let status =
                            loaded.and_then(|(layout, files)| s.apply_layout(layout, files, w, cx));
                        s.tabs.checkpoint_notice =
                            tr(status.err().unwrap_or("已恢复工作区布局")).into();
                        cx.notify();
                    });
                })
                .detach();
                Ok("正在恢复工作区…")
            } else {
                let layout = self.capture_layout(cx)?;
                let json = serde_json::to_string(&layout).map_err(|_| INVALID)?;
                platform::private_dir(path.parent().unwrap()).map_err(|_| INVALID)?;
                document::save(&path, &json).map_err(|_| INVALID)?;
                Ok("已保存工作区布局")
            }
        })();
        self.tabs.checkpoint_notice = tr(result.unwrap_or_else(|e| e)).into();
        cx.notify();
    }
}
