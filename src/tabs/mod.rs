use super::*;
mod actions;
mod checkpoint;
pub(super) mod split;
mod strip;
mod transfer;
use actions::Closed;
use std::mem::take;
use std::{fs, path::Path};
pub(crate) use strip::DragTab;
use workspace::label;

// Only inactive documents live here. The active document stays in Editor.
#[derive(Default)]
struct Tab {
    folds: editor::writing::Folds,
    id: split::Buffer,
    path: Option<PathBuf>,
    text: String,
    saved: String,
    history: history::History,
    autosave: recovery::Autosave,
    dirty: bool,
    cursor: Option<usize>,
    scroll: f32,
    reading: Option<viewport::Reading>,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Location(
    PathBuf,
    Option<usize>,
    f32,
    #[serde(default)] bool,
    #[serde(default)] Option<viewport::Reading>,
);
type Session = (Vec<Location>, Option<PathBuf>, Vec<PathBuf>, bool, bool);

fn settings() -> Option<PathBuf> {
    if cfg!(feature = "layout-test") {
        return None;
    }
    crate::platform::data_path("session.json")
}
fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(),b.canonicalize()),(Ok(x),Ok(y)) if x==y)
}
impl Tab {
    fn read(path: PathBuf) -> std::io::Result<Self> {
        if !path.is_file() {
            return Err(std::io::Error::other("文件不存在或不可访问"));
        }
        let text = fs::read_to_string(&path)?;
        Ok(Self {
            path: Some(path),
            saved: text.clone(),
            text,
            ..Default::default()
        })
    }
}

#[derive(Default)]
pub(super) struct Tabs {
    parked: Vec<Tab>,
    pub(crate) index: usize,
    pinned: usize,
    closed: std::collections::VecDeque<Closed>,
    pub(super) recent: Vec<PathBuf>,
    pub recent_view: bool,
    pub stats: Option<Statistics>,
    last: String,
    strip: ScrollHandle,
    welcome: bool,
    pub(crate) checkpoint_notice: String,
}
// One cancellable job per active document. Dropping the tab state also
// drops its job, so a late result cannot replace the next tab's counters.
#[derive(Default)]
pub(crate) struct Statistics {
    counts: Option<(usize, usize)>,
    job: Option<Task<()>>,
    stale: bool,
}
impl Tabs {
    pub(crate) fn invalidate_statistics(&mut self) {
        if let Some(stats) = &mut self.stats {
            stats.job = None;
            stats.stale = true;
        }
    }

    pub fn batch_ready(&self, path: &Path, expected: Option<&str>, remove: bool) -> bool {
        self.parked
            .iter()
            .filter(|t| t.path.as_ref().is_some_and(|p| same(p, path)))
            .all(|t| !remove && !t.dirty && Some(t.text.as_str()) == expected && t.text == t.saved)
    }
    pub fn batch_sync(&mut self, path: &Path, text: &str) {
        for tab in self
            .parked
            .iter_mut()
            .filter(|t| t.path.as_ref().is_some_and(|p| same(p, path)))
        {
            tab.history.observe(&tab.text, text);
            tab.text = text.to_owned();
            tab.saved = tab.text.clone();
            tab.cursor = None;
            tab.autosave.clear();
        }
    }
    pub fn has_dirty(&self) -> bool {
        self.parked.iter().any(|t| t.dirty)
    }
    pub fn contains(&self, p: &Path) -> bool {
        self.parked
            .iter()
            .any(|t| t.path.as_ref().is_some_and(|a| same(a, p)))
    }
    pub fn under(&self, p: &Path) -> bool {
        self.parked
            .iter()
            .any(|t| t.path.as_ref().is_some_and(|a| a.starts_with(p)))
    }
    pub fn remember(&mut self, p: &Path) {
        self.recent.retain(|a| a != p);
        self.recent.insert(0, p.to_owned());
        self.recent.truncate(20);
    }
    pub fn forget(&mut self, p: &Path) {
        self.closed.retain(|c| !c.path.starts_with(p));
        self.recent.retain(|a| !a.starts_with(p));
    }
    pub fn rename(&mut self, f: impl Fn(&PathBuf) -> PathBuf) {
        for t in &mut self.parked {
            t.path = t.path.as_ref().map(&f);
        }
        for c in &mut self.closed {
            c.path = f(&c.path);
        }
        for p in &mut self.recent {
            *p = f(p);
        }
    }
    fn visual(&self, n: usize) -> usize {
        n + usize::from(n >= self.index)
    }
    fn reorder(&mut self, from: usize, to: usize) {
        if from == to || from > self.parked.len() || to > self.parked.len() {
            return;
        }
        if from == self.index {
            self.index = to;
            return;
        }
        let item = self.parked.remove(from - usize::from(from > self.index));
        if from < self.index && to >= self.index {
            self.index -= 1;
        } else if from > self.index && to <= self.index {
            self.index += 1;
        }
        self.parked.insert(to - usize::from(to > self.index), item);
    }
}
impl Editor {
    fn caret(&self, cx: &App) -> Option<usize> {
        self.active?;
        let at = self
            .live
            .as_ref()
            .map_or_else(|| self.entry.read(cx).cursor(), |l| l.cursor());
        Some(self.range().start + at)
    }
    fn park(&mut self, cx: &mut Context<Self>) -> bool {
        let cursor = self.caret(cx);
        let reading = self.reading();
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            self.message = "请先完成输入法选词".into();
            cx.notify();
            return false;
        }
        self.finish(cx);
        if self.dirty {
            match self
                .autosave
                .pause(self.path.as_deref(), &self.doc, &self.saved)
            {
                Ok(true) => {
                    self.saved = self.doc.clone();
                    self.dirty = false;
                }
                Ok(false) => {}
                Err(e) => {
                    self.message = format!("备份失败，请先保存：{e}");
                    cx.notify();
                    return false;
                }
            }
        }
        let tab = Tab {
            folds: take(&mut self.tools.writing.folds),
            id: self.buffer_id.clone(),
            path: self.path.take(),
            text: take(&mut self.doc),
            saved: take(&mut self.saved),
            history: take(&mut self.history),
            autosave: take(&mut self.autosave),
            dirty: self.dirty,
            cursor,
            scroll: self.sheet.offset().y.into(),
            reading,
        };
        self.tabs.parked.insert(self.tabs.index, tab);
        true
    }
    fn activate(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(ai) = &mut self.agent {
            ai.reset_document(w, cx);
        }
        let t = self.tabs.parked.remove(i);
        self.smooth = None;
        self.multi = Default::default();
        self.grid_state = Default::default();
        self.buffer_id = t.id;
        self.tools.writing.folds = t.folds;
        self.media = Default::default();
        self.cancel_ai_hint();
        self.layout_cache = Default::default();
        self.tabs.index = i;
        self.tabs.welcome = false;
        self.tabs.stats = None;
        self.tools.close();
        self.naming = None;
        self.active = None;
        self.live = None;
        self.raw = false;
        self.span = None;
        self.path = t.path;
        self.history = t.history;
        self.autosave = t.autosave;
        self.saved = t.saved;
        self.dirty = t.dirty;
        self.newline = if t.text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        self.math_cache.clear();
        self.formulas = Default::default();
        w.focus(&self.focus);
        if let Some(path) = &self.path {
            if let Some(tree) = &mut self.tree {
                tree.selected = if path.starts_with(&tree.root) {
                    path.clone()
                } else {
                    tree.root.clone()
                };
            }
        }
        // Incremental parsing is only valid within a single document.
        self.tools.jump = None;
        self.doc = t.text;
        self.blocks = blocks(&self.doc);
        if let Some(pos) = t.cursor {
            self.restore_caret(pos, w, cx);
        } else {
            if self.dirty {
                self.track_changes(true, cx);
            }
        }
        self.follow = false;
        self.layout_cache.resume = t.reading;
        self.sheet.set_offset(point(px(0.), px(t.scroll.min(0.))));
        self.tabs.strip.scroll_to_item(i);
        self.message = if self.dirty { "尚未保存" } else { "就绪" }.into();
        cx.notify();
    }
    fn switch(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || i > self.tabs.parked.len() || self.tabs.index == i {
            return;
        }
        if self.park(cx) {
            self.activate(i, w, cx);
        }
    }
    pub(crate) fn close_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || i > self.tabs.parked.len() {
            return;
        }
        if i < self.tabs.pinned {
            self.message = "标签已固定，请先取消固定".into();
            cx.notify();
            return;
        }
        if i != self.tabs.index {
            if self.tabs.close_parked(i) {
                self.persist(cx);
                cx.notify();
                return;
            }
            self.switch(i, w, cx);
        }
        if self.tabs.index == i {
            self.request_exit(Exit::Tab, w, cx);
        }
    }
    pub(super) fn cycle(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let len = self.tabs.parked.len() + 1;
        self.switch(
            (self.tabs.index + if back { len - 1 } else { 1 }) % len,
            w,
            cx,
        );
    }
    fn append(&mut self, t: Tab, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !(self.tabs.welcome && self.path.is_none() && !self.dirty) && !self.park(cx) {
            return false;
        }
        let i = self.tabs.parked.len();
        self.tabs.parked.push(t);
        self.activate(i, w, cx);
        true
    }
    pub(super) fn new_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.new_draft("", w, cx);
    }
    pub(super) fn new_draft(&mut self, content: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.pending && self.append(Tab::default(), w, cx) {
            self.edit(0, false, w, cx);
            if !content.is_empty() {
                self.splice_doc(0..0, content, w, cx);
            }
        }
    }
    pub(super) fn load(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        if self.path.as_ref().is_some_and(|a| same(a, &path)) {
            self.tabs.remember(&path);
            cx.notify();
            return;
        }
        if let Some(n) = self
            .tabs
            .parked
            .iter()
            .position(|t| t.path.as_ref().is_some_and(|a| same(a, &path)))
        {
            self.switch(self.tabs.visual(n), w, cx);
        } else {
            match Tab::read(path.clone()) {
                Ok(t) => {
                    if !self.append(t, w, cx) {
                        return;
                    }
                }
                Err(e) => {
                    self.message = format!("无法打开：{e}");
                    cx.notify();
                    return;
                }
            }
        }
        self.tabs.remember(&path);
    }

    pub(super) fn discard_tab(&mut self) {
        self.cancel_ai_hint();
        self.active = None;
        self.raw = false;
        self.live = None;
        self.span = None;
        self.doc = self.saved.clone();
        self.blocks = blocks(&self.doc);
        self.dirty = false;
        self.history = Default::default();
        self.tabs.stats = None;
    }
    pub(super) fn complete_exit(&mut self, exit: Exit, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(exit, Exit::Tab) {
            if let Some(p) = self.path.clone() {
                self.tabs.remember_closed(
                    p,
                    self.caret(cx),
                    self.sheet.offset().y.into(),
                    self.tabs.index,
                );
            }
            let empty = self.tabs.parked.is_empty();
            if empty {
                self.tabs.parked.push(Tab::default());
            }
            self.activate(self.tabs.index.min(self.tabs.parked.len() - 1), w, cx);
            self.tabs.welcome = empty;
            self.persist(cx);
            return;
        }
        if let Some(n) = self.tabs.parked.iter().position(|t| t.dirty) {
            let i = self.tabs.visual(n);
            self.switch(i, w, cx);
            if self.tabs.index == i {
                self.request_exit(exit, w, cx);
            }
            return;
        }
        self.persist(cx);
        termination::clear();
        match exit {
            Exit::App => cx.quit(),
            Exit::Window => w.remove_window(),
            Exit::Tab => unreachable!(),
        }
    }
    fn session(&self, cx: &App) -> Session {
        let mut files = vec![];
        for i in 0..=self.tabs.parked.len() {
            if i == self.tabs.index {
                if let Some(p) = &self.path {
                    files.push(Location(
                        p.clone(),
                        self.caret(cx),
                        self.sheet.offset().y.into(),
                        i < self.tabs.pinned,
                        self.reading(),
                    ));
                }
            } else {
                let t = &self.tabs.parked[i - usize::from(i > self.tabs.index)];
                if let Some(p) = &t.path {
                    files.push(Location(
                        p.clone(),
                        t.cursor,
                        t.scroll,
                        i < self.tabs.pinned,
                        t.reading,
                    ));
                }
            }
        }
        (
            files,
            self.path.clone(),
            self.tabs.recent.clone(),
            self.visible,
            self.tools.outline,
        )
    }
    pub(super) fn persist(&mut self, cx: &App) {
        let Some(file) = settings() else {
            return;
        };
        if let Ok(json) = serde_json::to_string(&self.session(cx))
            && json != self.tabs.last
        {
            if let Err(e) = fs::create_dir_all(file.parent().unwrap())
                .and_then(|_| document::save(&file, &json))
            {
                self.message = format!("无法记录工作区：{e}");
            } else {
                self.tabs.last = json;
            }
        }
    }
    fn restore_session(
        &mut self,
        (files, active, recent, visible, outline): Session,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.recent = recent;
        self.visible = visible;
        self.tools.outline = outline;
        let mut index = 0;
        for Location(p, cursor, scroll, pinned, reading) in files {
            if !workspace::note(&p) || self.tabs.parked.iter().any(|t| t.path.as_ref() == Some(&p))
            {
                continue;
            }
            if let Ok(mut t) = Tab::read(p) {
                if active == t.path {
                    index = self.tabs.parked.len();
                }
                if pinned && self.tabs.pinned == self.tabs.parked.len() {
                    self.tabs.pinned += 1;
                }
                t.cursor = cursor;
                t.scroll = scroll;
                t.reading = reading;
                self.tabs.parked.push(t);
            }
        }
        if !self.tabs.parked.is_empty() {
            self.activate(index, w, cx);
        }
    }
    pub(super) fn resume_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tabs.welcome = true;
        let Some(file) = settings() else {
            return;
        };
        if let Ok(data) = fs::read(file)
            && let Ok(session) = serde_json::from_slice(&data)
        {
            self.restore_session(session, w, cx);
        }
        cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(4))
                    .await;
                if editor.update(cx, |s, cx| s.persist(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }
    pub(super) fn show_recent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_outline(false, w, cx);
        self.tabs.recent_view = true;
    }
    pub(super) fn recent_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut d = div()
            .id("recent-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        d = d.child(div().p_2().text_xs().child(crate::locale::tr("工作区")));
        for (i, path) in self.panels.roots().enumerate() {
            let p = path.clone();
            d = d.child(
                div()
                    .id(("workspace", i))
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .when(self.tree.as_ref().is_some_and(|t| t.root == p), |d| {
                        d.bg(ink::active())
                    })
                    .hover(|d| d.bg(ink::hover()))
                    .child(div().truncate().child(label(path)))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(ink::muted())
                            .child(path.display().to_string()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.open_folder(p.clone(), w, cx))),
            );
        }
        d = d
            .child(button("打开目录").on_click(cx.listener(|s, _, w, cx| s.folder(&Folder, w, cx))))
            .child(div().p_2().text_xs().child(crate::locale::tr("最近笔记")));
        if self.tabs.recent.is_empty() {
            return d.child(div().p_2().child(crate::locale::tr("暂无最近打开的文件")));
        }
        for (i, path) in self.tabs.recent.iter().enumerate() {
            let p = path.clone();
            d = d.child(
                div()
                    .id(("recent", i))
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(ink::hover()))
                    .child(div().truncate().child(label(path)))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(ink::muted())
                            .child(path.parent().map(label).unwrap_or_default()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.load(p.clone(), w, cx))),
            );
        }
        d.child(button("清空记录").on_click(cx.listener(|s, _, _, cx| {
            s.tabs.recent.clear();
            s.persist(cx);
            cx.notify();
        })))
    }

    pub(super) fn statistics(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let fresh = self.tabs.stats.is_none();
        let stats = self.tabs.stats.get_or_insert_with(Statistics::default);
        if fresh || stats.stale {
            stats.stale = false;
            stats.job = Some(cx.spawn(async move |editor, cx| {
                // Coalesce keystrokes before copying or parsing the document.
                if !fresh {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(250))
                        .await;
                }
                let Ok(text) = editor.read_with(cx, |s, cx| s.snapshot(cx)) else {
                    return;
                };
                let status = cx
                    .background_executor()
                    .spawn(async move { counts(&text) })
                    .await;
                let _ = editor.update(cx, |s, cx| {
                    if let Some(stats) = &mut s.tabs.stats {
                        stats.counts = Some(status);
                        cx.notify();
                    }
                });
            }));
        }
        let item = div().id("reading-stats").min_w_0().truncate();
        let Some((han, words)) = stats.counts else {
            return item.child("…");
        };
        let minutes = (han * 2 + words * 3).div_ceil(600);
        let total = han + words;
        let (label, detail) = if crate::locale::is_english() {
            (
                format!("{total} words"),
                format!("{han} Chinese characters · {words} English words · ~{minutes} min"),
            )
        } else {
            (
                format!("{total} 字"),
                format!("中文 {han} 字 · 英文 {words} 词 · 约 {minutes} 分钟"),
            )
        };
        item.child(label).tooltip(move |w, cx| {
            gpui_component::tooltip::Tooltip::new(detail.clone()).build(w, cx)
        })
    }
}
fn counts(src: &str) -> (usize, usize) {
    use pulldown_cmark::{Event, Parser};
    use std::sync::OnceLock;
    static WORDS: OnceLock<regex::Regex> = OnceLock::new();
    let re =
        WORDS.get_or_init(|| regex::Regex::new(r"\p{Han}|[A-Za-z]+(?:['’-][A-Za-z]+)*").unwrap());
    let (mut han, mut words) = (0, 0);
    for ev in Parser::new_ext(src, pulldown_cmark::Options::ENABLE_MATH) {
        if let Event::Text(t) = ev {
            for m in re.find_iter(&t) {
                if m.as_str().as_bytes()[0].is_ascii_alphabetic() {
                    words += 1;
                } else {
                    han += 1;
                }
            }
        }
    }
    (han, words)
}

#[cfg(test)]
mod tests {
    use super::{Tab, Tabs, counts};
    #[test]
    fn old_sessions_are_unpinned() {
        let s: super::Session =
            serde_json::from_str(r#"[[["a.md",3,-7.0]],"a.md",[],true,false]"#).unwrap();
        assert!(!s.0[0].3);
        assert!(s.0[0].4.is_none());
    }
    #[test]
    fn mixed_counts() {
        assert_eq!(
            counts("# 中文 ABC, don't [Test](https://example.org) $x$"),
            (2, 3)
        );
    }
    #[test]
    fn drag_across_current_tab() {
        let mut t = Tabs::default();
        t.index = 1;
        for name in ["a", "b", "c"] {
            t.parked.push(Tab {
                text: name.into(),
                ..Default::default()
            });
        }
        t.reorder(0, 3);
        assert_eq!(t.index, 0);
        assert_eq!(t.parked[2].text, "a");
        t.reorder(0, 2);
        t.reorder(3, 0);
        assert_eq!(t.index, 3);
        assert_eq!(t.parked[0].text, "a");
        for i in 0..22 {
            t.remember(std::path::Path::new(&format!("{i}.md")));
        }
        t.remember(std::path::Path::new("10.md"));
        assert_eq!(t.recent.len(), 20);
        assert_eq!(t.recent[0].to_str(), Some("10.md"));
    }
}

#[cfg(feature = "layout-test")]
pub(super) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("甲.md");
    let b = dir.path().join("乙-用于测试标题栏横向滚动的长文件名.md");
    fs::write(&a, "甲\n\n".repeat(50)).unwrap();
    fs::write(&b, "乙").unwrap();
    editor.update(cx, |s, cx| {
        s.load(a.clone(), w, cx);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            let mut session = None;
            for (i, key) in [
                "right",
                "",
                "",
                "cmd-t",
                "x",
                "ctrl-tab",
                "ctrl-shift-tab",
                "cmd-z",
                "cmd-w",
                "cmd-shift-r",
                "",
                "",
                "cmd-w",
                "",
                "cmd-shift-t",
                "",
            ]
            .iter()
            .enumerate()
            {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(300))
                    .await;
                cx.update(|w, cx| {
                    eprintln!("tabs {i}: {key}");
                    if !key.is_empty() {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| match i {
                        0 => {
                            // A single short tab should leave space after the new-tab button.
                            assert_eq!(s.tabs.strip.bounds().size.width, px(172.));
                            assert_eq!(s.caret(cx), Some(3));
                            s.follow = false;
                            s.sheet.set_offset(point(px(0.), px(-240.)));
                        }
                        1 => {
                            w.resize(size(px(610.), px(480.)));
                            s.load(b.clone(), w, cx);
                            s.load(a.clone(), w, cx);
                        }
                        2 => {
                            assert_eq!(s.tabs.parked.len(), 1);
                            assert_eq!(s.caret(cx), Some(3));
                            assert!(s.sheet.offset().y < px(-100.));
                        }
                        3 => assert_eq!(s.tabs.parked.len(), 2),
                        4 => {
                            let bounds = s.tabs.strip.bounds();
                            eprintln!("window: {:?} tab strip: {bounds:?}", w.viewport_size());
                            assert!(bounds.size.width >= px(185.) && bounds.size.height <= px(40.));
                            assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(TITLE_HEIGHT));
                            assert_eq!(s.snapshot(cx), "x");
                            let original = s.tabs.index;
                            let drag = s.tab_drag(original, "未保存".into());
                            s.drop_tab(&drag, 0, cx);
                            assert_eq!(s.tabs.index, 0);
                            assert_eq!(s.snapshot(cx), "x");
                            let drag = s.tab_drag(0, "未保存".into());
                            s.drop_tab(&drag, original, cx);
                            s.open_split(None, 2, w, cx);
                        }
                        5 => {
                            assert!(cx.windows().len() >= 2);
                            assert_eq!(s.path.as_ref(), Some(&a));
                            assert!(s.tabs.has_dirty());
                        }
                        6 => assert_eq!(s.snapshot(cx), "x"),
                        7 => assert!(!s.dirty),
                        8 => assert_eq!(s.path.as_ref(), Some(&b)),
                        9 => {
                            assert!(s.tabs.recent_view);
                            let data = serde_json::to_string(&s.session(cx)).unwrap();
                            session = Some(serde_json::from_str(&data).unwrap());
                        }
                        10 => {
                            s.tabs = Tabs::default();
                            s.restore_session(session.take().unwrap(), w, cx);
                            assert_eq!(s.path.as_ref(), Some(&b));
                            s.switch(0, w, cx);
                        }
                        11 => {
                            s.pin_tab(0, cx);
                            let session = serde_json::from_str(
                                &serde_json::to_string(&s.session(cx)).unwrap(),
                            )
                            .unwrap();
                            s.tabs = Tabs::default();
                            s.restore_session(session, w, cx);
                            assert_eq!(s.tabs.pinned, 1);
                            assert_eq!(s.caret(cx), Some(3));
                            assert!(s.sheet.offset().y < px(-100.));
                        }
                        12 => {
                            assert_eq!(s.path.as_ref(), Some(&a));
                            assert_eq!(s.tabs.parked.len(), 1);
                            s.open_split(Some(1),1,w,cx);
                            let layout=serde_json::to_string(&s.capture_layout(cx).unwrap()).unwrap();
                            assert!(!layout.contains("甲\\n"));
                            s.split=None;
                            s.switch(1,w,cx);
                            s.resume_layout(serde_json::from_str(&layout).unwrap(),w,cx).unwrap();
                            assert!(s.split.as_ref().unwrap().below);
                            assert_eq!(s.caret(cx),Some(3));
                            assert_eq!(s.tabs.pinned,1);
                            s.split=None;
                            let missing=layout.replace(&b.to_string_lossy().to_string(),"/missing-not-a-moyink-test.md");
                            assert!(s.resume_layout(serde_json::from_str(&missing).unwrap(),w,cx).is_err());
                            assert_eq!(s.path.as_ref(),Some(&a));
                            s.new_tab(w, cx);
                            s.replace_text_in_range(None, "草稿", w, cx);
                            assert!(s.resume_layout(serde_json::from_str(&layout).unwrap(),w,cx).is_err());
                            assert_eq!(s.snapshot(cx),"草稿");
                            eprintln!("Checkpoint: split, cursor, pin, missing file and dirty guard passed");
                            s.close_others(s.tabs.index, w, cx);
                            assert_eq!(s.snapshot(cx), "草稿");
                            assert_eq!(s.tabs.parked.len(), 1);
                            assert_eq!(s.tabs.parked[0].path.as_ref(), Some(&a));
                        }
                        13 => {
                            fs::write(&b, "外部更新").unwrap();
                        }
                        14 => {
                            assert_eq!(s.path.as_ref(), Some(&b));
                            assert_eq!(s.snapshot(cx), "外部更新");
                            assert_eq!(s.tabs.index, 1);
                            s.close_others(1, w, cx);
                            assert_eq!(s.tabs.parked.len(), 2);
                            assert!(s.tabs.has_dirty());
                            s.pin_tab(0, cx);
                            assert_eq!(s.tabs.pinned, 0);
                        }
                        _ => {
                            s.switch(2, w, cx);
                            assert_eq!(s.snapshot(cx), "草稿");
                        }
                    })
                })
                .unwrap();
            }
            drop(dir);
            std::process::exit(0);
        })
        .detach();
}
