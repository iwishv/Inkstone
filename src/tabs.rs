use super::*;
pub(super) mod split;
use gpui_component::InteractiveElementExt;
use std::mem::take;
use std::{fs, path::Path};
use workspace::label;

// Only inactive documents live here. The active document stays in Editor.
#[derive(Default)]
struct Tab {
    id: split::Buffer,
    path: Option<PathBuf>,
    text: String,
    saved: String,
    history: history::History,
    autosave: recovery::Autosave,
    dirty: bool,
    cursor: Option<usize>,
    scroll: f32,
}
type Location = (PathBuf, Option<usize>, f32);
type Session = (Vec<Location>, Option<PathBuf>, Vec<PathBuf>, bool, bool);

fn settings() -> Option<PathBuf> {
    if cfg!(feature = "layout-test") {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/Application Support/Inkstone/session.json"),
    )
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
    index: usize,
    pub(super) recent: Vec<PathBuf>,
    pub recent_view: bool,
    pub stats: Option<String>,
    last: String,
    strip: ScrollHandle,
    welcome: bool,
}
impl Tabs {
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
        self.recent.retain(|a| !a.starts_with(p));
    }
    pub fn rename(&mut self, f: impl Fn(&PathBuf) -> PathBuf) {
        for t in &mut self.parked {
            t.path = t.path.as_ref().map(&f);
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
            id: self.buffer_id.clone(),
            path: self.path.take(),
            text: take(&mut self.doc),
            saved: take(&mut self.saved),
            history: take(&mut self.history),
            autosave: take(&mut self.autosave),
            dirty: self.dirty,
            cursor,
            scroll: self.sheet.offset().y.into(),
        };
        self.tabs.parked.insert(self.tabs.index, tab);
        true
    }
    fn activate(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(ai) = &mut self.agent {
            ai.reset_document(w, cx);
        }
        let t = self.tabs.parked.remove(i);
        self.buffer_id = t.id;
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
        if let Some(pos) = t.cursor {
            self.restore_doc(t.text, pos, w, cx);
        } else {
            self.doc = t.text;
            self.blocks = blocks(&self.doc);
            if self.dirty {
                self.track_changes(true, cx);
            }
        }
        self.follow = false;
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
    fn close_at(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || i > self.tabs.parked.len() {
            return;
        }
        if i != self.tabs.index {
            let n = i - usize::from(i > self.tabs.index);
            if !self.tabs.parked[n].dirty {
                self.tabs.parked.remove(n);
                if i < self.tabs.index {
                    self.tabs.index -= 1;
                }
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
        if !self.pending && self.append(Tab::default(), w, cx) {
            self.edit(0, false, w, cx);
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
            if self.tabs.parked.is_empty() {
                self.tabs.parked.push(Tab::default());
            }
            self.activate(self.tabs.index.min(self.tabs.parked.len() - 1), w, cx);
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
                    files.push((p.clone(), self.caret(cx), self.sheet.offset().y.into()));
                }
            } else {
                let t = &self.tabs.parked[i - usize::from(i > self.tabs.index)];
                if let Some(p) = &t.path {
                    files.push((p.clone(), t.cursor, t.scroll));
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
        for (p, cursor, scroll) in files {
            if !workspace::note(&p) || self.tabs.parked.iter().any(|t| t.path.as_ref() == Some(&p))
            {
                continue;
            }
            if let Ok(mut t) = Tab::read(p) {
                if active == t.path {
                    index = self.tabs.parked.len();
                }
                t.cursor = cursor;
                t.scroll = scroll;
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
        if self.tabs.recent.is_empty() {
            return d.child(div().p_2().child("暂无最近打开的文件"));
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

    pub(super) fn tab_strip(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("tabs")
            .flex()
            .flex_initial()
            .min_w_0()
            .gap_1()
            .overflow_x_scroll()
            .track_scroll(&self.tabs.strip);
        for i in 0..=self.tabs.parked.len() {
            let current = i == self.tabs.index;
            let (path, dirty) = if current {
                (&self.path, self.dirty)
            } else {
                let tab = &self.tabs.parked[i - usize::from(i > self.tabs.index)];
                (&tab.path, tab.dirty)
            };
            let name = path
                .as_ref()
                .map(|p| label(p))
                .unwrap_or_else(|| format!("未命名 {}", i + 1));
            let drag = DragTab(i, name.clone());
            let full_name = name.clone();
            list = list.child(
                div()
                    .id(("tab", i))
                    .flex()
                    .w(px(172.))
                    .min_w(px(88.))
                    .h(px(30.))
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .text_color(ink::muted())
                    .hover(|d| d.bg(ink::hover()))
                    .when(current, |d| {
                        d.bg(ink::active())
                            .text_color(ink::accent())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_double_click(|_, _, cx| cx.stop_propagation())
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(full_name.clone()).build(w, cx)
                    })
                    .drag_over::<DragTab>(|d, _, _, _| d.bg(ink::active()))
                    .on_drag(drag, |info, _, _, cx| cx.new(|_| info.clone()))
                    .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<DragTab>, w, cx| {
                        if e.drag(cx).0 != i {
                            return;
                        }
                        let p = e.event.position;
                        let size = w.viewport_size();
                        if p.x < px(-6.)
                            || p.x > size.width + px(6.)
                            || p.y < px(-6.)
                            || p.y > size.height + px(6.)
                        {
                            if cx.stop_active_drag(w) {
                                s.open_split(Some(i), 2, w, cx);
                            }
                        }
                    }))
                    .on_drop(cx.listener(move |s, t: &DragTab, _, cx| {
                        if !s.pending {
                            s.tabs.reorder(t.0, i);
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(if dirty { format!("● {name}") } else { name })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, _, w, cx| s.switch(i, w, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id(("close", i))
                            .flex_shrink_0()
                            .rounded_sm()
                            .px_1()
                            .hover(|d| d.bg(ink::hover()).text_color(ink::danger()))
                            .child("×")
                            .on_click(cx.listener(move |s, _, w, cx| s.close_at(i, w, cx))),
                    ),
            );
        }
        div()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(list)
            .child(
                button("+")
                    .px_2()
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new("新建标签页  ⌘T").build(w, cx)
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.new_tab(w, cx))),
            )
    }
    pub(super) fn statistics(&mut self, cx: &App) -> String {
        if let Some(v) = &self.tabs.stats {
            return v.clone();
        }
        let (han, words) = counts(&self.snapshot(cx));
        let minutes = (han * 2 + words * 3).div_ceil(600);
        let status = format!("中文 {han} 字  ·  英文 {words} 词  ·  约 {minutes} 分钟");
        self.tabs.stats = Some(status.clone());
        status
    }
}
#[derive(Clone)]
pub(super) struct DragTab(pub usize, String);
impl Render for DragTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(ink::active())
            .text_color(ink::accent())
            .child(self.1.clone())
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
                        }
                        5 => {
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
                        _ => {
                            assert_eq!(s.caret(cx), Some(3));
                            assert!(s.sheet.offset().y < px(-100.));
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
