use super::*;
mod graph;
#[cfg(test)]
mod tests {
    use super::{Index, Mode, catalog, links, score};
    use std::fs;
    #[test]
    fn wiki_excludes_code() {
        let doc = "[[甲|链接]] `[[乙]]`\n\n```\n[[丙]]\n```\n";
        assert_eq!(
            links(doc).into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            ["甲"]
        );
        assert!(score("HexPlane.md", "hpl").is_some());
    }
    #[test]
    fn duplicate_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("子")).unwrap();
        for file in ["甲.md", "子/甲.md", ".隐藏.md", "乙.md"] {
            fs::write(root.join(file), "[[乙]]").unwrap();
        }
        let idx = Index::build(&root);
        assert_eq!(idx.paths.len(), 3);
        assert_eq!(idx.candidates("甲").len(), 2);
        assert_eq!(idx.title(idx.candidates("子/甲")[0]), "子/甲");
        let p = root.join("乙.md");
        let (items, _) = catalog(root.clone(), Mode::Open, None, vec![p.clone()], None);
        assert_eq!(items[0].caption, "乙.md");
        let (rows, _) = catalog(
            root,
            Mode::Relations,
            Some((p, "[[甲]] [[丙]]".into())),
            vec![],
            None,
        );
        assert_eq!(rows.len(), 4);
        assert_eq!(rows.iter().filter(|c| c.path.is_none()).count(), 2);
    }
}
#[cfg(feature = "layout-test")]
pub(super) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    versions::TEST_BASE.set(base.join(".versions")).unwrap();
    fs::write(base.join("甲.md"), "笔记").unwrap();
    fs::write(base.join("乙.md"), "[[甲]]").unwrap();
    editor.update(cx, |s, cx| {
        s.tree = Some(Tree::open(base.clone()).unwrap());
        s.load(base.join("甲.md"), w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for i in 0..18 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                cx.update(|w, cx| {
                    if let Some(key) = match i {
                        0 => Some("cmd-p"),
                        2 => Some("down"),
                        3 => Some("escape"),
                        6 | 9 => Some("enter"),
                        10 => Some("cmd-shift-k"),
                        12 => Some("escape"),
                        _ => None,
                    } {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!("nav {i} {}", s.nav.shown.len());
                        match i {
                            1 => assert_eq!(s.nav.shown.len(), 2),
                            2 => assert_eq!(s.nav.selected, 1),
                            4 => {
                                assert!(s.nav.mode.is_none());
                                s.restore_doc(String::new(), 0, w, cx);
                                s.replace_text_in_range(None, "/", w, cx);
                            }
                            5 => assert!(s.nav.mode == Some(Mode::Insert)),
                            7 => {
                                assert_eq!(s.snapshot(cx), "# ");
                                s.restore_doc("笔记".into(), 6, w, cx);
                                for _ in 0..2 {
                                    s.replace_text_in_range(None, "[", w, cx);
                                }
                            }
                            8 => {
                                assert!(s.nav.mode == Some(Mode::Link));
                                s.nav.input.update(cx, |v, cx| v.set_value("乙", w, cx));
                            }
                            10 => assert_eq!(s.snapshot(cx), "笔记[[乙]]"),
                            11 => assert_eq!(s.nav.shown.len(), 2),
                            13 => {
                                s.restore_doc("- a\n- b".into(), 7, w, cx);
                                s.tab_field(false, w, cx);
                                assert_eq!(s.snapshot(cx), "- a\n  - b");
                                s.tab_field(true, w, cx);
                                assert_eq!(s.snapshot(cx), "- a\n- b");
                                assert!(s.list_key(None, w, cx));
                                assert_eq!(s.snapshot(cx), "- a\n- b\n- ");
                                assert!(s.list_key(None, w, cx));
                                assert_eq!(s.snapshot(cx), "- a\n- b\n");
                                s.restore_doc("甲\n\n乙".into(), 0, w, cx);
                                s.move_block(0, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "乙\n\n甲");
                            }
                            14 => {
                                s.restore_doc("[[乙]]".into(), 0, w, cx);
                                assert!(s.follow_wiki("[[乙]]", 2, w, cx));
                            }
                            17 => assert_eq!(s.path.as_ref(), Some(&base.join("乙.md"))),
                            _ => {}
                        }
                    });
                })
                .unwrap();
            }
            drop(tmp);
            std::process::exit(0);
        })
        .detach();
}
use std::{collections::HashMap, fs, path::Path};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Graph,
    Cite,
    Doi,
    Open,
    Link,
    Insert,
    Relations,
}
#[derive(Clone)]
struct Choice {
    caption: String,
    detail: String,
    path: Option<PathBuf>,
    insert: Option<String>,
}
pub(super) struct Navigator {
    graph: graph::Graph,
    pub mode: Option<Mode>,
    input: Entity<InputState>,
    items: Vec<Choice>,
    shown: Vec<usize>,
    selected: usize,
    task: Option<Task<()>>,
    status: String,
    origin: Option<PathBuf>,
    root: Option<PathBuf>,
    range: Range<usize>,
    source: String,
    scroll: ScrollHandle,
}

fn score(name: &str, q: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let name = name.to_lowercase();
    let stem = name.rsplit('/').next().unwrap_or(&name);
    if stem == q || stem.strip_suffix(".md") == Some(q) {
        return Some(0);
    }
    if stem.starts_with(q) {
        return Some(1);
    }
    if stem.contains(q) {
        return Some(2);
    }
    if name.contains(q) {
        return Some(3);
    }
    let mut chars = name.chars();
    let mut gaps = 0;
    for c in q.chars() {
        gaps += chars.position(|a| a == c)?;
    }
    Some(4 + gaps)
}
fn links(text: &str) -> Vec<(Range<usize>, String)> {
    use pulldown_cmark::{Event, Parser, Tag};
    static WIKI: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\[\[([^\[\]\n\r]+)\]\]").unwrap());
    if !text.contains("[[") {
        return vec![];
    }
    let mut ignored = Parser::new(text)
        .into_offset_iter()
        .filter_map(|(e, r)| {
            matches!(e, Event::Code(_) | Event::Start(Tag::CodeBlock(_))).then_some(r)
        })
        .peekable();
    let mut out = vec![];
    for m in WIKI.captures_iter(text) {
        let at = m.get(0).unwrap().range();
        while ignored.peek().is_some_and(|r| r.end <= at.start) {
            ignored.next();
        }
        if ignored.peek().is_some_and(|r| r.start < at.end) || text[..at.start].ends_with('\\') {
            continue;
        }
        let name = m[1].split(['|', '#']).next().unwrap().trim();
        if !name.is_empty() {
            out.push((at, name.to_owned()));
        }
    }
    out
}
fn stem(name: &str) -> &str {
    if workspace::note(Path::new(name)) {
        name.rsplit_once('.').unwrap().0
    } else {
        name
    }
}
fn key(name: &str) -> String {
    name.to_lowercase()
}
#[derive(Default)]
struct Index {
    paths: Vec<String>,
    names: HashMap<String, Vec<usize>>,
    partial: bool,
}
impl Index {
    fn build(root: &Path) -> Self {
        let mut index = Self::default();
        let mut dirs = vec![root.to_owned()];
        let mut left = 20000;
        'scan: while let Some(dir) = dirs.pop() {
            if dir.canonicalize().ok().as_ref() != Some(&dir) {
                index.partial = true;
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                index.partial = true;
                continue;
            };
            for e in entries.flatten() {
                if left == 0 {
                    index.partial = true;
                    break 'scan;
                }
                left -= 1;
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(kind) = e.file_type() else { continue };
                let p = e.path();
                if kind.is_dir() {
                    dirs.push(p);
                } else if kind.is_file()
                    && workspace::note(&p)
                    && let Some(name) = p.strip_prefix(root).ok().and_then(Path::to_str)
                {
                    index.paths.push(name.into());
                }
            }
        }
        index.paths.sort();
        for (i, name) in index.paths.iter().enumerate() {
            index
                .names
                .entry(format!("./{}", key(name)))
                .or_default()
                .push(i);
            let file = name.rsplit('/').next().unwrap();
            for alias in [name.as_str(), stem(name), file, stem(file)] {
                let ids = index.names.entry(key(alias)).or_default();
                if ids.last() != Some(&i) {
                    ids.push(i);
                }
            }
        }
        index
    }
    fn candidates(&self, name: &str) -> &[usize] {
        self.names
            .get(&key(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    fn title(&self, i: usize) -> String {
        let path = &self.paths[i];
        let file = path.rsplit('/').next().unwrap();
        for name in [stem(file), stem(path), path] {
            if self.candidates(name) == [i] {
                return name.to_owned();
            }
        }
        format!("./{path}")
    }
}

fn catalog(
    root: PathBuf,
    mode: Mode,
    active: Option<(PathBuf, String)>,
    recent: Vec<PathBuf>,
    jump: Option<String>,
) -> (Vec<Choice>, String) {
    let index = Index::build(&root);
    let mut rows = Vec::new();
    let mut partial = index.partial;
    if mode == Mode::Relations {
        let Some((path, text)) = active else {
            return (rows, "请先打开目录内的笔记".into());
        };
        let Some(id) = index.paths.iter().position(|n| root.join(n) == path) else {
            return (rows, "当前笔记不在此目录中".into());
        };
        let mut bytes = 32 * 1024 * 1024usize;
        for (i, name) in index.paths.iter().enumerate() {
            let p = root.join(name);
            if i == id {
                continue;
            }
            if bytes == 0 {
                partial = true;
                break;
            }
            let Ok(doc) = agent::work::resolve(&root, name).and_then(|p| agent::work::read(&p))
            else {
                partial = true;
                continue;
            };
            bytes = bytes.saturating_sub(doc.len());
            if links(&doc).iter().any(|(_, n)| index.candidates(n) == [id]) {
                rows.push(Choice {
                    caption: name.clone(),
                    detail: "↙ 反向引用".into(),
                    path: Some(p),
                    insert: None,
                });
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (_, name) in links(&text) {
            if !seen.insert(name.clone()) {
                continue;
            }
            let (detail, path) = match index.candidates(&name) {
                [n] => ("↗ 当前笔记引用", Some(root.join(&index.paths[*n]))),
                [] => ("失效 · 未找到目标", None),
                _ => ("同名 · 请使用相对路径", None),
            };
            rows.push(Choice {
                caption: format!("[[{name}]]"),
                detail: detail.into(),
                path,
                insert: None,
            });
        }
    } else {
        for (i, name) in index.paths.iter().enumerate() {
            if jump
                .as_ref()
                .is_some_and(|n| !index.candidates(n).contains(&i))
            {
                continue;
            }
            let path = root.join(name);
            let title = index.title(i);
            if mode == Mode::Link && title.contains(['[', ']', '|', '#', '\n']) {
                continue;
            }
            let recent = recent.contains(&path);
            rows.push(Choice {
                caption: name.clone(),
                detail: if recent {
                    "最近".into()
                } else {
                    String::new()
                },
                path: Some(path),
                insert: Some(format!("[[{title}]]")),
            });
        }
        rows.sort_by_key(|item| {
            recent
                .iter()
                .position(|p| Some(p) == item.path.as_ref())
                .unwrap_or(usize::MAX)
        });
    }
    let status = if partial {
        "部分文件未索引"
    } else if jump.is_some() && rows.is_empty() {
        "链接目标不存在"
    } else if jump.is_some() && rows.len() > 1 {
        "存在同名笔记，请选择"
    } else {
        ""
    };
    (rows, status.into())
}
impl Navigator {
    pub fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("输入名称或关键词…"));
        cx.subscribe(&input, |s, _, e: &InputEvent, cx| {
            if s.nav.mode.is_some() && matches!(e, InputEvent::Change) {
                s.nav.filter(cx);
                cx.notify();
            }
        })
        .detach();
        let editor = cx.weak_entity();
        cx.intercept_keystrokes(move |e, w, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let nav = &editor.read(cx).nav;
            if nav.mode.is_none()
                || !nav.input.read(cx).focus_handle(cx).is_focused(w)
                || !matches!(e.keystroke.key.as_str(), "up" | "down" | "escape")
            {
                return;
            }
            cx.stop_propagation();
            w.prevent_default();
            editor.update(cx, |s, cx| {
                if e.keystroke.key == "escape" {
                    s.close_nav(w, cx);
                    return;
                }
                let n = &mut s.nav;
                let len = n.shown.len();
                if len > 0 {
                    n.selected = if e.keystroke.key == "up" {
                        (n.selected + len - 1) % len
                    } else {
                        (n.selected + 1) % len
                    };
                    n.scroll.scroll_to_item(n.selected);
                    cx.notify();
                }
            });
        })
        .detach();
        Self {
            graph: Default::default(),
            mode: None,
            input,
            items: vec![],
            shown: vec![],
            selected: 0,
            task: None,
            status: String::new(),
            origin: None,
            root: None,
            range: 0..0,
            source: String::new(),
            scroll: ScrollHandle::new(),
        }
    }
    fn filter(&mut self, cx: &App) {
        if self.mode == Some(Mode::Doi) {
            self.shown = vec![0];
            return;
        }
        let q = self.input.read(cx).value().trim().to_lowercase();
        let mut ranked: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, c)| score(&c.caption, &q).map(|n| (n, i)))
            .collect();
        ranked.sort_unstable();
        if self.mode == Some(Mode::Graph) {
            self.graph.filter(&mut ranked);
        }
        self.shown = ranked.into_iter().take(100).map(|(_, i)| i).collect();
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
}

impl Editor {
    pub(super) fn navigate(
        &mut self,
        mode: Mode,
        jump: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending {
            return;
        }
        if self.library.open {
            self.close_library(w, cx);
        }
        if self.settings.open {
            self.toggle_settings(w, cx);
        }
        self.tools.close();
        self.cancel_ai_hint();
        self.nav.mode = Some(mode);
        self.nav.graph = Default::default();
        self.nav.origin = self.path.clone();
        self.nav.root = self.tree.as_ref().map(|t| t.root.clone());
        self.nav.items.clear();
        self.nav.shown.clear();
        self.nav.task = None;
        self.nav.status = String::new();
        self.nav.input.update(cx, |v, cx| {
            v.set_value("", w, cx);
            v.focus(w, cx);
        });
        self.nav.selected = 0;
        cx.notify();
        if mode == Mode::Doi {
            self.nav.items.push(Choice {
                caption: "输入 DOI 后按回车查询 Crossref".into(),
                detail: String::new(),
                path: None,
                insert: None,
            });
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Cite {
            self.nav.items = self
                .bib
                .iter()
                .map(|(key, title)| Choice {
                    caption: format!("{key} · {title}"),
                    detail: String::new(),
                    path: None,
                    insert: Some(format!("[@{key}]")),
                })
                .collect();
            if self.bib.is_empty() {
                self.nav.status = "请在「文献」菜单导入 BibTeX、DOI 或 Zotero".into();
            }
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Insert {
            self.nav.items = [
                ("一级标题 H1", "# "),
                ("二级标题 H2", "## "),
                ("三级标题 H3", "### "),
                ("无序列表 bullet", "- "),
                ("有序列表 number", "1. "),
                ("任务列表 todo", "- [ ] "),
                ("引用 quote", "> 引用内容"),
                (
                    "表格 table",
                    "| 列一 | 列二 |\n| --- | --- |\n| 内容 | 内容 |",
                ),
                ("代码块 code", "```\n代码\n```"),
                ("公式 math", "$$\nE=mc^2\n$$"),
                ("分隔线 divider", "---"),
            ]
            .into_iter()
            .map(|(caption, s)| Choice {
                caption: caption.into(),
                detail: String::new(),
                insert: Some(s.into()),
                path: None,
            })
            .collect();
            self.nav.filter(cx);
            return;
        }
        let recent = self.tabs.recent.clone();
        let Some(root) = self.nav.root.clone() else {
            if mode == Mode::Open {
                self.nav.items = recent
                    .into_iter()
                    .filter(|p| p.is_file())
                    .map(|p| Choice {
                        caption: workspace::label(&p),
                        detail: "最近".into(),
                        path: Some(p),
                        insert: None,
                    })
                    .collect();
                self.nav.filter(cx);
            }
            self.nav.status = "打开目录后可搜索全部笔记".into();
            return;
        };
        let active = if matches!(mode, Mode::Relations | Mode::Graph) {
            self.path.clone().map(|p| (p, self.snapshot(cx)))
        } else {
            None
        };
        let follow = jump.is_some();
        self.nav.status = "正在读取目录…".into();
        let task = cx.background_executor().spawn(async move {
            if mode == Mode::Graph {
                return graph::Graph::build(root, active);
            }
            let (items, status) = catalog(root, mode, active, recent, jump);
            (items, status, graph::Graph::default())
        });
        self.nav.task = Some(cx.spawn_in(w, async move |editor, cx| {
            let (items, status, graph) = task.await;
            let _ = cx.update(|w, cx| {
                let _ = editor.update(cx, |s, cx| {
                    if s.nav.mode != Some(mode) {
                        return;
                    }
                    s.nav.items = items;
                    s.nav.graph = graph;
                    s.nav.status = status;
                    s.nav.filter(cx);
                    if follow && s.nav.items.len() == 1 {
                        s.choose_nav(0, w, cx);
                    }
                    cx.notify();
                });
            });
        }));
    }
    pub(super) fn close_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.nav.mode = None;
        self.nav.task = None;
        self.nav.items.clear();
        self.nav.shown.clear();
        self.nav.source.clear();
        w.focus(&self.focus);
        cx.notify();
    }
    fn choose_nav(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = self.nav.mode else { return };
        let Some(item) = self
            .nav
            .shown
            .get(index)
            .and_then(|i| self.nav.items.get(*i))
            .cloned()
        else {
            return;
        };
        let same = self.nav.root.as_ref() == self.tree.as_ref().map(|t| &t.root);
        if !same || self.path != self.nav.origin {
            self.close_nav(w, cx);
            return;
        }
        if mode == Mode::Doi {
            let doi = self.nav.input.read(cx).value().to_string();
            self.close_nav(w, cx);
            self.import_bib(None, Some(doi), cx);
            return;
        }
        if matches!(mode, Mode::Link | Mode::Insert | Mode::Cite) {
            let Some(mut content) = item.insert else {
                return;
            };
            if self.snapshot(cx) != self.nav.source {
                self.close_nav(w, cx);
                return;
            }
            let range = self.nav.range.clone();
            if mode == Mode::Insert {
                content = content.replace('\n', self.newline);
            }
            self.close_nav(w, cx);
            self.splice_doc(range, &content, w, cx);
        } else if let Some(path) = item.path {
            if self.nav.root.as_ref().is_some_and(|r| {
                path.strip_prefix(r)
                    .ok()
                    .and_then(Path::to_str)
                    .is_none_or(|n| agent::work::resolve(r, n).is_err())
            }) || !path.is_file()
            {
                self.nav.status = "文件已移动或不存在".into();
                cx.notify();
                return;
            }
            self.close_nav(w, cx);
            self.load(path, w, cx);
        }
    }
    pub(super) fn suggest_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.nav.mode.is_some() || self.span.is_some() || !self.focus.is_focused(w) {
            return;
        }
        let Some(l) = self.live.as_ref() else { return };
        let i = l.cursor();
        if !l.selection().is_empty() || l.marked.is_some() {
            return;
        }
        let (mode, range) = if l.text()[..i].ends_with("[[") && self.tree.is_some() {
            let close = l.text()[i..]
                .chars()
                .take(2)
                .take_while(|c| *c == ']')
                .count();
            (Mode::Link, i - 2..i + close)
        } else if l.text()[..i].ends_with('@')
            && !self.bib.is_empty()
            && l.text()[..i - 1]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.' | '-' | '['))
        {
            (Mode::Cite, i - 1..i)
        } else if l.text() == "/" && l.part.is_none() {
            (Mode::Insert, 0..1)
        } else {
            return;
        };
        let at = self.range().start;
        self.nav.range = at + range.start..at + range.end;
        self.nav.source = self.snapshot(cx);
        self.navigate(mode, None, w, cx);
    }
    pub(super) fn cite(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.nav.source = self.snapshot(cx);
        let at = self
            .selection_range()
            .map_or(self.nav.source.len(), |r| r.end);
        self.nav.range = at..at;
        self.navigate(Mode::Cite, None, w, cx);
    }
    pub(super) fn follow_wiki(
        &mut self,
        text: &str,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((_, name)) = links(text).into_iter().find(|(r, _)| r.contains(&at)) {
            self.navigate(Mode::Open, Some(name), w, cx);
            return true;
        }
        false
    }
    pub(super) fn nav_view(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let n = &self.nav;
        let title = match n.mode.unwrap() {
            Mode::Graph => return self.graph_view(w, cx),
            Mode::Open => "快速打开",
            Mode::Cite => "插入文献引用",
            Mode::Doi => "通过 DOI 导入文献",
            Mode::Link => "链接笔记",
            Mode::Insert => "插入内容",
            Mode::Relations => "双向链接",
        };
        let mut list = div()
            .id("nav-list")
            .max_h(
                (w.viewport_size().height - px(230.))
                    .max(px(86.))
                    .min(px(350.)),
            )
            .overflow_y_scroll()
            .track_scroll(&n.scroll);
        for (i, id) in n.shown.iter().enumerate() {
            let c = &n.items[*id];
            list = list.child(
                div()
                    .id(("choice", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(i == n.selected, |d| {
                        d.bg(ink::active()).text_color(ink::accent())
                    })
                    .hover(|d| d.bg(ink::hover()))
                    .child(div().flex_1().min_w_0().truncate().child(c.caption.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(if c.path.is_none() && n.mode == Some(Mode::Relations) {
                                ink::danger()
                            } else {
                                ink::muted()
                            })
                            .child(c.detail.clone()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_nav(i, w, cx))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(62.))
            .bg(rgba(0x12241b26))
            .child(
                div()
                    .w(px(510.))
                    .p_3()
                    .bg(ink::paper())
                    .rounded_lg()
                    .shadow_lg()
                    .text_sm()
                    .text_color(ink::text())
                    .capture_action(cx.listener(|s, _: &gpui_component::input::Enter, w, cx| {
                        cx.stop_propagation();
                        w.prevent_default();
                        if !s
                            .nav
                            .input
                            .update(cx, |v, cx| v.marked_text_range(w, cx).is_some())
                        {
                            s.choose_nav(s.nav.selected, w, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pb_2()
                            .child(title)
                            .child(
                                button("关闭")
                                    .on_click(cx.listener(|s, _, w, cx| s.close_nav(w, cx))),
                            ),
                    )
                    .child(Input::new(&n.input))
                    .child(list)
                    .child(div().pt_2().text_xs().text_color(ink::muted()).child(
                        if !n.status.is_empty() {
                            n.status.clone()
                        } else if n.shown.is_empty() {
                            "没有匹配项".into()
                        } else {
                            "↑ ↓ 选择    ↵ 确认    Esc 取消".into()
                        },
                    )),
            )
    }
}
