use super::*;
mod commands;
mod graph;
mod index;
mod proof;
mod tags;
mod templates;
use index::{Index, catalog, links, score};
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
            for i in 0..47 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                if i == 27 {
                    // First-time Unicode tag indexing runs on the background executor.
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                    while cx
                        .update(|_, cx| {
                            let nav = &editor.read(cx).nav;
                            assert!(
                                nav.mode == Some(Mode::Tags),
                                "tag view closed: {}",
                                nav.status
                            );
                            nav.status == "正在读取目录…"
                        })
                        .unwrap()
                    {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "tag indexing timed out"
                        );
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(100))
                            .await;
                    }
                }
                cx.update(|w, cx| {
                    if let Some(key) = match i {
                        0 => Some("cmd-p"),
                        18 => Some("cmd-shift-p"),
                        20 => Some("enter"),
                        22 => Some("escape"),
                        32 => Some("cmd-z"),
                        40 | 45 => Some("cmd-z"),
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
                            11 => {
                                assert!(s.nav.links_open);
                                assert_eq!(s.nav.dock.items.len(), 2);
                                let left = s.visible;
                                s.show_reference(false, w, cx);
                                assert!(s.tools.outline && !s.nav.links_open);
                                s.toggle_right(w,cx);
                                assert!(!s.right_visible());
                                assert_eq!(s.visible,left);
                                assert_eq!(s.snapshot(cx),"笔记[[乙]]");
                            }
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
                            19 => {
                                assert!(s.nav.mode == Some(Mode::Commands));
                                s.nav
                                    .input
                                    .update(cx, |v, cx| v.set_value("quick open", w, cx));
                            }
                            21 => assert!(s.nav.mode == Some(Mode::Open)),
                            17 => assert_eq!(s.path.as_ref(), Some(&base.join("乙.md"))),
                            23 => s.navigate(Mode::Graph, None, w, cx),
                            25 => {
                                let i = s
                                    .nav
                                    .shown
                                    .iter()
                                    .position(|id| s.nav.items[*id].caption == "甲.md")
                                    .unwrap();
                                s.choose_nav(i, w, cx);
                                assert_eq!(s.path.as_ref(), Some(&base.join("甲.md")));
                                fs::write(base.join("丙.md"), "#研究").unwrap();
                                s.navigate(Mode::Tags, None, w, cx);
                            }
                            27 => {
                                assert_eq!(s.nav.shown.len(), 1, "{}", s.nav.status);
                                s.choose_nav(0, w, cx);
                                s.choose_nav(0, w, cx);
                                assert_eq!(s.path.as_ref(), Some(&base.join("丙.md")));
                                s.restore_doc("手写草稿".into(), 0, w, cx);
                                s.navigate(Mode::Templates, None, w, cx);
                            }
                            28 => {
                                s.choose_nav(0, w, cx);
                                assert!(s.path.is_none());
                                assert!(s.snapshot(cx).contains("论文阅读"));
                                s.load(base.join("丙.md"), w, cx);
                                assert_eq!(s.snapshot(cx), "手写草稿");
                                eprintln!("Graph, tags and template draft passed");
                                s.navigate(Mode::Tags, None, w, cx);
                            }
                            30 => {
                                s.nav
                                    .input
                                    .update(cx, |v, cx| v.set_value("测试标签", w, cx));
                                s.change_tag(tags::TagAction::Add, w, cx);
                                assert_eq!(s.snapshot(cx), "手写草稿\n\n#测试标签");
                            }
                            33 => {
                                assert_eq!(s.snapshot(cx), "手写草稿");
                                fs::create_dir(base.join("模板")).unwrap();
                                fs::write(base.join("模板/示例.md"), "# 原模板").unwrap();
                                s.navigate(Mode::Templates, None, w, cx);
                            }
                            35 => {
                                s.choose_nav(4, w, cx);
                                assert!(s.path.is_none());
                                assert_eq!(s.snapshot(cx), "# 原模板");
                                s.splice_doc(0..0, "编辑副本", w, cx);
                                assert_eq!(
                                    fs::read_to_string(base.join("模板/示例.md")).unwrap(),
                                    "# 原模板"
                                );
                                eprintln!("Tag undo and custom template isolation passed");
                            }
                            36 => {
                                s.restore_doc("~~~rust\nlet x = 1;\n~~~".into(), 0, w, cx);
                                s.finish(cx);
                            }
                            37 => s.choose_language(0, 3..7, w, cx),
                            38 => s.choose_nav(2, w, cx),
                            39 => assert_eq!(s.snapshot(cx), "~~~python\nlet x = 1;\n~~~"),
                            41 => {
                                assert_eq!(s.snapshot(cx), "~~~rust\nlet x = 1;\n~~~");
                                s.restore_doc(String::new(), 0, w, cx);
                                s.replace_text_in_range(None, "/", w, cx);
                            }
                            42 => s.nav.input.update(cx, |v, cx| v.set_value("img", w, cx)),
                            43 => s.choose_nav(0, w, cx),
                            44 => {
                                assert_eq!(s.snapshot(cx), "![图片]()");
                                assert_eq!(s.live.as_ref().unwrap().cursor(), "![图片](".len());
                            }
                            46 => {
                                assert_eq!(s.snapshot(cx), "/");
                                eprintln!("Language, image snippet and undo passed");
                            }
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
    Commands,
    Timeline,
    Images,
    Proof,
    Graph,
    Tags,
    Templates,
    Language,
    Cite,
    Equation,
    Caption,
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
mod dock;
pub(super) struct Navigator {
    pub(crate) links_open: bool,
    dock: dock::Links,
    pictures: Vec<media::manager::Entry>,
    buffer: tabs::split::Buffer,
    graph: graph::Graph,
    tags: tags::Catalog,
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

impl Navigator {
    pub fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let input =
            cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("输入名称或关键词…")));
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
            links_open: false,
            dock: Default::default(),
            graph: Default::default(),
            tags: Default::default(),
            mode: None,
            input,
            items: vec![],
            shown: vec![],
            selected: 0,
            task: None,
            status: String::new(),
            pictures: vec![],
            buffer: Default::default(),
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
            .filter_map(|(i, c)| {
                (if self.mode == Some(Mode::Commands) {
                    commands::rank(i, &q)
                } else {
                    score(&c.caption, &q)
                })
                .map(|n| (n, i))
            })
            .collect();
        ranked.sort_unstable();
        if self.mode == Some(Mode::Graph) {
            self.graph.filter(&mut ranked);
        }
        let limit = if matches!(self.mode, Some(Mode::Images | Mode::Timeline | Mode::Proof)) {
            256
        } else {
            100
        };
        self.shown = ranked.into_iter().take(limit).map(|(_, i)| i).collect();
        self.selected = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }
}

impl Editor {
    pub(crate) fn choose_language(
        &mut self,
        i: usize,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending || self.blocks.get(i).is_none_or(|b| !b.code) {
            return;
        }
        let at = self.block_start(i);
        self.nav.source = self.snapshot(cx);
        if self.nav.source.get(at + range.start..at + range.end)
            != self.doc[self.blocks[i].source.clone()].get(range.clone())
        {
            return;
        }
        self.nav.range = at + range.start..at + range.end;
        self.navigate(Mode::Language, None, w, cx);
    }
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
        self.tools.close();
        self.cancel_ai_hint();
        self.nav.mode = Some(mode);
        self.nav.graph = Default::default();
        self.nav.tags = Default::default();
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
        if matches!(mode, Mode::Images | Mode::Timeline | Mode::Proof) {
            if self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                self.nav.status = "请先返回即时编辑并完成输入".into();
                return;
            }
            self.nav.buffer = self.buffer_id.clone();
            self.nav.source = self.snapshot(cx);
            if mode == Mode::Proof {
                self.nav.status = crate::locale::tr("正在检查排版…").into();
                let doc = self.nav.source.clone();
                let job = cx
                    .background_executor()
                    .spawn(async move { proof::inspect(&doc) });
                self.nav.task = Some(cx.spawn(async move |editor, cx| {
                    let hits = job.await;
                    let _ = editor.update(cx, |s, cx| {
                        let n = &mut s.nav;
                        if n.mode != Some(Mode::Proof) {
                            return;
                        }
                        let mut line = 1;
                        let mut from = 0;
                        for hit in hits {
                            let at = hit.offset;
                            line += n.source[from..at].bytes().filter(|c| *c == b'\n').count();
                            from = at;
                            let start = n.source.ceil_char_boundary(at.saturating_sub(24));
                            let end = n.source.floor_char_boundary((at + 60).min(n.source.len()));
                            let snippet = n.source[start..end].replace(['\r', '\n'], " ");
                            n.items.push(Choice {
                                caption: format!("{} · {}", crate::locale::tr(hit.kind), snippet),
                                detail: format!("L{line}"),
                                path: None,
                                insert: Some(at.to_string()),
                            });
                        }
                        n.status = crate::locale::tr(if n.items.is_empty() {
                            "未发现排版问题"
                        } else {
                            "仅提示 · 选择后跳转至所在段落 · 最多 256 项"
                        })
                        .into();
                        n.filter(cx);
                        cx.notify();
                    });
                }));
            } else if mode == Mode::Timeline {
                for forward in [false, true] {
                    for (i, label) in self.history.entries(forward).into_iter().enumerate() {
                        let caption = format!(
                            "{} {} 步 · {label}",
                            if forward { "重做" } else { "撤销" },
                            i + 1
                        );
                        self.nav.items.push(Choice {
                            caption,
                            detail: String::new(),
                            path: None,
                            insert: Some(if forward { "redo" } else { "undo" }.into()),
                        });
                    }
                }
                self.nav.status = "仅当前标签 · 选择一行执行对应步数，不删除图片附件".into();
                self.nav.filter(cx);
            } else {
                self.nav.status = "正在检查本地图片…".into();
                let doc = self.nav.source.clone();
                let note = self.path.clone();
                let job = cx
                    .background_executor()
                    .spawn(async move { media::manager::scan(&doc, note.as_deref()) });
                self.nav.task = Some(cx.spawn(async move |editor, cx| {
                    let pictures = job.await;
                    let _ = editor.update(cx, |s, cx| {
                        if s.nav.mode != Some(Mode::Images) {
                            return;
                        }
                        let n = &mut s.nav;
                        n.items = pictures
                            .iter()
                            .enumerate()
                            .map(|(i, p)| Choice {
                                caption: format!("#{} · {}", i + 1, p.url),
                                detail: p.detail.clone(),
                                path: None,
                                insert: None,
                            })
                            .collect();
                        n.status = format!(
                            "共 {} 处 · 显示前 256 项，可搜 #序号 · 原图保留",
                            pictures.len()
                        );
                        n.pictures = pictures;
                        n.filter(cx);
                        cx.notify();
                    });
                }));
            }
            return;
        }
        if mode == Mode::Commands {
            self.nav.items = commands::items(&self.settings.values);
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Language {
            self.nav.items = ui::code::LANGUAGES
                .iter()
                .map(|&name| Choice {
                    caption: if name == "text" {
                        "纯文本".into()
                    } else {
                        name.into()
                    },
                    insert: Some(name.into()),
                    path: None,
                    detail: String::new(),
                })
                .collect();
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Templates {
            self.nav.items = templates::items(self.nav.root.as_deref());
            self.nav.status = "在新标签创建草稿 · 可将自定义 .md 放在工作区的「模板」目录".into();
            self.nav.filter(cx);
            return;
        }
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
        if mode == Mode::Caption {
            let index = crate::captions::Index::new(&blocks(&self.nav.source), &self.nav.source);
            self.nav.items = index
                .entries
                .iter()
                .filter(|item| index.get(&item.key).is_some())
                .map(|item| Choice {
                    caption: format!("{}  {}", item.number, item.title),
                    detail: item.key.clone(),
                    path: None,
                    insert: Some(format!(r"\ref{{{}}}", item.key)),
                })
                .collect();
            if self.nav.items.is_empty() {
                self.nav.status =
                    "暂无可引用图表；重名时可在图表前一行写 <!-- fig:名称 --> 或 <!-- tab:名称 -->"
                        .into();
            }
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Equation {
            self.nav.items = self
                .formulas
                .names()
                .filter_map(|key| {
                    let (n, _) = self.formulas.target(key)?;
                    Some(Choice {
                        caption: key.clone(),
                        detail: format!("公式 ({n})"),
                        path: None,
                        insert: Some(format!(r"\eqref{{{key}}}")),
                    })
                })
                .collect();
            if self.nav.items.is_empty() {
                self.nav.status = r"请先在独立公式中加入 \label{名称}，同名标签不参与引用".into();
            }
            self.nav.filter(cx);
            return;
        }
        if mode == Mode::Cite {
            self.nav.items = self
                .bib
                .iter()
                .map(|(key, title)| Choice {
                    caption: format!("{key} · {}", title.summary()),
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
            self.nav.items = live::insert_menu::BLOCKS
                .iter()
                .map(|(name, keys, _)| Choice {
                    caption: format!("{name}  {keys}"),
                    detail: String::new(),
                    path: None,
                    insert: Some(name.to_string()),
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
        let active = if matches!(mode, Mode::Relations | Mode::Graph | Mode::Tags) {
            self.path.clone().map(|p| (p, self.snapshot(cx)))
        } else {
            None
        };
        let follow = jump.is_some();
        self.nav.status = "正在读取目录…".into();
        if mode == Mode::Tags {
            let task = cx
                .background_executor()
                .spawn(async move { tags::collect(&root, active) });
            self.nav.task = Some(cx.spawn(async move |editor, cx| {
                let tags = task.await;
                let _ = editor.update(cx, |s, cx| {
                    if s.nav.mode == Some(Mode::Tags) {
                        s.nav.tags = tags;
                        s.nav.list_tags(None, cx);
                        cx.notify();
                    }
                });
            }));
            return;
        }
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
        self.nav.pictures.clear();
        w.focus(&self.focus);
        cx.notify();
    }
    fn current_snapshot(&self, cx: &App) -> bool {
        !self.pending
            && !self.raw
            && self.nav.buffer.same(&self.buffer_id)
            && self.nav.origin == self.path
            && self.live.as_ref().is_none_or(|l| l.marked.is_none())
            && self.snapshot(cx) == self.nav.source
    }
    fn choose_nav(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = self.nav.mode else { return };
        if mode == Mode::Commands {
            if let Some(&id) = self.nav.shown.get(index) {
                self.close_nav(w, cx);
                commands::execute(id, self, w, cx);
            }
            return;
        }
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
        if matches!(mode, Mode::Timeline | Mode::Images | Mode::Proof) {
            let id = self.nav.shown[index];
            if !self.current_snapshot(cx) {
                self.close_nav(w, cx);
                self.message = "正文已变化，请重新打开".into();
                return;
            }
            if mode == Mode::Timeline {
                let forward = item.insert.as_deref() == Some("redo");
                let count = self.nav.items[..=id]
                    .iter()
                    .filter(|v| v.insert == item.insert)
                    .count();
                self.close_nav(w, cx);
                self.travel_edits(forward, count, w, cx);
            } else {
                let pos = if mode == Mode::Proof {
                    let Some(offset) = item.insert.as_deref().and_then(|s| s.parse::<usize>().ok())
                    else {
                        return;
                    };
                    offset
                } else {
                    self.nav.pictures[id].offset
                };
                self.close_nav(w, cx);
                self.finish(cx);
                self.tools.jump = Some(
                    self.blocks
                        .partition_point(|b| b.source.start <= pos)
                        .saturating_sub(1),
                );
                self.follow = false;
                cx.notify();
            }
            return;
        }
        if mode == Mode::Templates {
            match templates::content(&item, self.nav.root.as_deref()) {
                Ok(text) => {
                    self.close_nav(w, cx);
                    self.new_draft(&text, w, cx);
                }
                Err(msg) => {
                    self.nav.status = msg;
                    cx.notify();
                }
            }
            return;
        }
        if mode == Mode::Tags && item.path.is_none() {
            self.nav.input.update(cx, |v, cx| v.set_value("", w, cx));
            self.nav.list_tags(Some(item.caption), cx);
            cx.notify();
            return;
        }
        if mode == Mode::Doi {
            let doi = self.nav.input.read(cx).value().to_string();
            self.close_nav(w, cx);
            self.import_bib(None, Some(doi), cx);
            return;
        }
        if matches!(
            mode,
            Mode::Link
                | Mode::Insert
                | Mode::Cite
                | Mode::Language
                | Mode::Equation
                | Mode::Caption
        ) {
            let Some(content) = item.insert else {
                return;
            };
            if self.snapshot(cx) != self.nav.source {
                self.close_nav(w, cx);
                return;
            }
            let range = self.nav.range.clone();
            self.close_nav(w, cx);
            if mode == Mode::Insert {
                if let Some((snippet, pos)) = live::insert_menu::snippet(&content, self.newline) {
                    if self.live.is_none() {
                        return;
                    }
                    let start = self.range().start;
                    if let Some(l) = &mut self.live
                        && range.start >= start
                        && l.text().get(range.start - start..range.end - start) == Some("/")
                    {
                        let at = range.start - start + pos;
                        l.apply_format(range.start - start..range.end - start, &snippet, at..at);
                        self.changed(cx);
                    }
                }
                return;
            }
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
    pub(crate) fn equation_reference(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.reference_menu(Mode::Equation, w, cx);
    }
    pub(crate) fn caption_reference(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.reference_menu(Mode::Caption, w, cx);
    }
    fn reference_menu(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        self.nav.source = self.snapshot(cx);
        let at = self
            .selection_range()
            .map_or(self.nav.source.len(), |r| r.end);
        self.nav.range = at..at;
        self.schedule_math(cx);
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
            Mode::Tags => "笔记标签 · 输入标签名或选择已有标签",
            Mode::Templates => "从模板新建",
            Mode::Language => "代码块语言",
            Mode::Commands => "命令面板",
            Mode::Proof => crate::locale::tr("排版检查"),
            Mode::Images => "图片管理",
            Mode::Timeline => "撤销与重做",
            Mode::Open => "快速打开",
            Mode::Cite => "插入文献引用",
            Mode::Equation => "插入公式引用",
            Mode::Caption => "插入图表引用",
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
                    .when(
                        n.mode == Some(Mode::Images)
                            && n.pictures[*id].target.is_some()
                            && self.path.is_some(),
                        |d| {
                            let id = *id;
                            d.child(
                                button("压缩副本")
                                    .id(("compress", id))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        cx.stop_propagation();
                                        if !s.current_snapshot(cx) {
                                            s.close_nav(w, cx);
                                            s.message = "正文已变化，请重新打开".into();
                                            return;
                                        }
                                        if let Some(entry) = s.nav.pictures.get(id).cloned() {
                                            s.close_nav(w, cx);
                                            s.shrink_copy(entry, w, cx);
                                        }
                                    })),
                            )
                        },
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
                            .child(crate::locale::tr(title))
                            .child(
                                button("关闭")
                                    .on_click(cx.listener(|s, _, w, cx| s.close_nav(w, cx))),
                            ),
                    )
                    .child(Input::new(&n.input))
                    .when(n.mode == Some(Mode::Tags) && n.root.is_some(), |d| {
                        d.child(self.tag_controls(cx))
                    })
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
