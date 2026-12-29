use super::*;
#[cfg(all(
    feature = "layout-test",
    target_os = "macos",
    not(feature = "portable-pdf")
))]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let first = root.join("甲.md");
    let paper = root.join("论文(测试).pdf");
    std::fs::copy("target/smoke.pdf", &paper).unwrap();
    std::fs::write(&first, "甲 [[乙]]").unwrap();
    std::fs::write(root.join("乙.md"), "乙").unwrap();
    editor.update(cx, |s, cx| {
        s.tree = Some(Tree::open(root.clone()).unwrap());
        s.load(first.clone(), w, cx);
        s.bib.insert("paper".into(), "Title".into());
        s.open_split(None, 0, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for i in 0..19 {
                if i == 10 {
                    for _ in 0..100 {
                        if !cx
                            .update(|_, cx| {
                                editor
                                    .read(cx)
                                    .reader
                                    .as_ref()
                                    .unwrap()
                                    .translating_sample()
                            })
                            .unwrap()
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(100))
                            .await;
                    }
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(480))
                    .await;
                cx.update(|w, cx| {
                    eprintln!("research step {i}");
                    editor.update(cx, |s, cx| match i {
                        0 => {
                            let v = s.split.as_ref().unwrap().pane.read(cx).input.clone();
                            v.update(cx, |v, cx| {
                                v.restore_doc(v.doc.clone(), 0, w, cx);
                                v.replace_text_in_range(None, "同步", w, cx)
                            });
                        }
                        1 => {
                            assert!(s.snapshot(cx).contains("同步"));
                            s.open_split(None, 1, w, cx);
                        }
                        2 => {
                            s.open_split(None, 2, w, cx);
                        }
                        3 => {
                            assert!(cx.windows().len() >= 2);
                            s.load(root.join("乙.md"), w, cx);
                        }
                        4 => {
                            assert!(
                                s.split
                                    .as_ref()
                                    .unwrap()
                                    .pane
                                    .read(cx)
                                    .base
                                    .contains("同步")
                            );
                            assert_eq!(s.snapshot(cx), "乙");
                            s.split = None;
                            s.navigate(navigator::Mode::Graph, None, w, cx);
                        }
                        5 => {
                            assert!(s.nav.mode == Some(navigator::Mode::Graph));
                            s.close_nav(w, cx);
                            s.restore_doc("乙".into(), 3, w, cx);
                            s.replace_text_in_range(None, "@", w, cx);
                        }
                        6 => assert!(s.nav.mode == Some(navigator::Mode::Cite)),
                        8 => {
                            assert!(s.snapshot(cx).contains("[@paper]"));
                            s.bibliography(w, cx);
                        }
                        9 => {
                            assert!(s.snapshot(cx).contains("参考文献"));
                            s.open_pdf(paper.clone(), 1, w, cx);
                            s.reader.as_ref().unwrap().sample(false);
                            s.pdf_action(15, w, cx);
                            s.pdf_action(19, w, cx);
                            s.pdf_action(10, w, cx);
                            assert!(s.reader.is_none());
                            s.open_pdf(paper.clone(), 0, w, cx);
                            s.reader.as_ref().unwrap().sample(true);
                            s.mock_translation(w, cx);
                            s.pdf_action(17, w, cx);
                        }
                        10 => {
                            s.reader.as_ref().unwrap().sample(true);
                            s.pdf_action(17, w, cx);
                            s.reader
                                .as_ref()
                                .unwrap()
                                .check_annotations(&root.join("批注.pdf"));
                            s.pdf_action(8, w, cx);
                            let note = s.snapshot(cx);
                            assert!(note.contains("#page=1&ink=kit:"));
                            assert!(s.follow_pdf(&note, note.find("#page=1").unwrap(), w, cx));
                            s.reader.as_ref().unwrap().check_jump();
                            assert_eq!(
                                std::fs::read(&paper).unwrap(),
                                std::fs::read("target/smoke.pdf").unwrap()
                            );
                            s.navigate(navigator::Mode::Graph, None, w, cx);
                        }
                        11 => s.close_nav(w, cx),
                        12 => {
                            s.reader.take().unwrap().hide();
                            s.load(first.clone(), w, cx);
                        }
                        13 => assert!(s.snapshot(cx).contains("同步")),
                        14 => s.mock_review(w, cx),
                        16 => {
                            assert_eq!(s.snapshot(cx), "原句");
                            s.mock_review(w, cx);
                        }
                        18 => assert_eq!(s.snapshot(cx), "新句"),
                        _ => {}
                    });
                    if i == 7 || i == 17 {
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                    }
                    if i == 15 {
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    }
                })
                .unwrap();
            }
            drop(tmp);
            std::process::exit(0)
        })
        .detach();
}
use std::rc::Rc;
#[derive(Clone, Default)]
pub(crate) struct Buffer(Rc<()>);
impl Buffer {
    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
pub(crate) struct Split {
    pub pane: Entity<Source>,
    pub below: bool,
}
pub(crate) struct Source {
    main: AnyWindowHandle,
    editor: WeakEntity<Editor>,
    id: Buffer,
    base: String,
    name: String,
    input: Entity<Editor>,
    detached: bool,
    stale: bool,
}
impl Source {
    pub(super) fn checkpoint(&self, cx: &App) -> Option<(PathBuf, Option<usize>, f32)> {
        let e = self.input.read(cx);
        if self.stale
            || e.live.as_ref().is_some_and(|l| l.marked.is_some())
            || e.snapshot_if_changed(cx, &self.base).is_some()
        {
            return None;
        }
        Some((e.path.clone()?, e.caret(cx), e.sheet.offset().y.into()))
    }
    pub(super) fn resume_position(
        &self,
        pos: Option<usize>,
        scroll: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |e, cx| {
            if let Some(pos) = pos {
                e.restore_caret(pos, w, cx);
            }
            e.follow = false;
            e.sheet.set_offset(point(px(0.), px(scroll.min(0.))));
            cx.notify();
        });
    }
}
impl Editor {
    // Missing tab, unchanged tab, or an updated snapshot.
    fn buffer_change(&self, id: &Buffer, base: &str, cx: &App) -> Option<Option<String>> {
        if self.buffer_id.same(id) {
            Some(self.snapshot_if_changed(cx, base))
        } else {
            self.tabs
                .parked
                .iter()
                .find(|t| t.id.same(id))
                .map(|t| (t.text != base).then(|| t.text.clone()))
        }
    }
    fn sync_source(
        &mut self,
        id: &Buffer,
        base: &str,
        next: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending || !matches!(self.buffer_change(id, base, cx), Some(None)) {
            return false;
        }
        if self.buffer_id.same(id) {
            if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                return false;
            }
            self.finish(cx);
            self.history.observe(&self.doc, &next);
            self.update_document(next);
            self.follow = false;
            self.track_changes(self.doc != self.saved, cx);
            self.message = "分屏已同步".into();
        } else if let Some(t) = self.tabs.parked.iter_mut().find(|t| t.id.same(id)) {
            t.history.observe(&t.text, &next);
            t.text = next;
            t.dirty = t.text != t.saved;
            t.cursor = None;
            if t.dirty {
                if let Err(e) = t.autosave.backup(t.path.as_deref(), &t.text) {
                    self.message = format!("备份失败：{e}");
                }
            } else {
                t.autosave.clear();
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }
    pub(crate) fn open_split(
        &mut self,
        visual: Option<usize>,
        kind: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending {
            return;
        }
        self.tools.writing.focus = false;
        let i = visual.unwrap_or(self.tabs.index);
        let (id, path, text) = if i == self.tabs.index {
            (self.buffer_id.clone(), self.path.clone(), self.snapshot(cx))
        } else if let Some(t) = self.tabs.parked.get(i - usize::from(i > self.tabs.index)) {
            (t.id.clone(), t.path.clone(), t.text.clone())
        } else {
            return;
        };
        let name = path
            .as_ref()
            .map(|p| workspace::label(p))
            .unwrap_or_else(|| "未命名".into());
        let prefs = self.settings.values.clone();
        let owner = cx.entity();
        let main = w.window_handle();
        if kind == 2 {
            cx.defer(move |cx| {
                let result = cx.open_window(
                    WindowOptions {
                        titlebar: Some(TitlebarOptions {
                            title: Some(format!("{name} · 墨页").into()),
                            ..Default::default()
                        }),
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(670.), px(630.)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    move |win, cx| {
                        let pane = cx.new(|cx| {
                            Source::new(owner, id, text, path, prefs, name, Some(main), win, cx)
                        });
                        cx.new(|cx| Root::new(pane, win, cx))
                    },
                );
                if let Err(e) = result {
                    eprintln!("打开窗口失败: {e}");
                }
            });
        } else {
            if self.reader.is_some() {
                self.message = "请先关闭 PDF 阅读器".into();
                cx.notify();
                return;
            }
            let pane = cx.new(|cx| Source::new(owner, id, text, path, prefs, name, None, w, cx));
            self.split = Some(Split {
                pane,
                below: kind == 1,
            });
            self.visible = false;
            cx.notify();
        }
    }
}
impl Source {
    fn new(
        owner: Entity<Editor>,
        id: Buffer,
        base: String,
        path: Option<std::path::PathBuf>,
        prefs: settings::Values,
        name: String,
        main: Option<AnyWindowHandle>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut child = Editor::new(w, cx);
            child.embedded = true;
            child.settings.values = prefs;
            child.visible = false;
            child.tree = None;
            child.path = path;
            child.newline = if base.contains("\r\n") { "\r\n" } else { "\n" };
            child.update_document(base.clone());
            child.saved = base.clone();
            child
        });
        cx.observe(&input, |s, input, cx| {
            if s.stale {
                return;
            }
            let child = input.read(cx);
            if child.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                return;
            }
            let Some(next) = child.snapshot_if_changed(cx, &s.base) else {
                return;
            };
            let ok = s
                .editor
                .update(cx, |editor, cx| {
                    editor.sync_source(&s.id, &s.base, next.clone(), cx)
                })
                .unwrap_or(false);
            if ok {
                s.base = next;
            } else {
                s.stale = true;
            }
            cx.notify();
        })
        .detach();
        cx.observe_in(&owner, w, |s, editor, _, cx| {
            if s.stale {
                return;
            }
            if editor
                .read(cx)
                .live
                .as_ref()
                .is_some_and(|l| l.marked.is_some())
            {
                return;
            }
            let Some(change) = editor.read(cx).buffer_change(&s.id, &s.base, cx) else {
                s.stale = true;
                cx.notify();
                return;
            };
            let prefs = editor.read(cx).settings.values.clone();
            let child = s.input.read(cx);
            if change.is_some()
                && (child.live.as_ref().is_some_and(|l| l.marked.is_some())
                    || child.snapshot_if_changed(cx, &s.base).is_some())
            {
                s.stale = true;
                cx.notify();
                return;
            }
            if change.is_some() || prefs != child.settings.values {
                s.input.update(cx, |v, cx| {
                    v.settings.values = prefs;
                    if let Some(text) = change {
                        v.finish(cx);
                        v.tabs.invalidate_statistics();
                        v.history = Default::default();
                        v.saved = text.clone();
                        v.update_document(text.clone());
                        v.dirty = false;
                        v.follow = false;
                        s.base = text;
                    }
                    cx.notify();
                });
                cx.notify();
            }
        })
        .detach();
        let detached = main.is_some();
        if detached {
            cx.observe_release_in(&owner, w, |_, _, w, _| w.remove_window())
                .detach();
            w.focus(&input.read(cx).focus);
        }
        Self {
            editor: owner.downgrade(),
            main: main.unwrap_or_else(|| w.window_handle()),
            id,
            base,
            name,
            input,
            detached,
            stale: false,
        }
    }
    fn save_buffer(&self, cx: &mut Context<Self>) {
        if self.stale {
            return;
        }
        let id = self.id.clone();
        let handle = self.main;
        let editor = self.editor.clone();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, w, cx| {
                let _ = editor.update(cx, |s, cx| {
                    if !s.buffer_id.same(&id)
                        && let Some(i) = s.tabs.parked.iter().position(|t| t.id.same(&id))
                    {
                        s.switch(s.tabs.visual(i), w, cx);
                    }
                    if s.buffer_id.same(&id) {
                        s.save(&Save, w, cx);
                    }
                });
            });
        });
    }
    fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.detached {
            w.remove_window();
        } else {
            let _ = self.editor.update(cx, |s, cx| {
                s.split = None;
                w.focus(&s.focus);
                cx.notify();
            });
        }
    }
}

impl Render for Source {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(ink::paper())
            .p_2()
            .gap_2()
            .min_h_0()
            .min_w_0()
            .on_action(cx.listener(|s, _: &CloseNote, w, cx| s.close(w, cx)))
            .on_action(cx.listener(|s, _: &Save, _, cx| {
                cx.stop_propagation();
                s.save_buffer(cx);
            }))
            .on_action(cx.listener(|_, _: &Quit, _, cx| {
                cx.stop_propagation();
                termination::request();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(format!("编辑 · {}", self.name)),
                    )
                    .when(!self.detached, |d| {
                        d.child(button("切换方向").on_click(cx.listener(|s, _, _, cx| {
                            let _ = s.editor.update(cx, |e, cx| {
                                if let Some(split) = &mut e.split {
                                    split.below = !split.below;
                                }
                                cx.notify();
                            });
                        })))
                    })
                    .when(!self.stale, |d| {
                        d.child(
                            button("保存").on_click(cx.listener(|s, _, _, cx| s.save_buffer(cx))),
                        )
                    })
                    .child(button("关闭").on_click(cx.listener(|s, _, w, cx| s.close(w, cx)))),
            )
            .when(self.stale, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::danger())
                        .child(crate::locale::tr(
                            "原标签已关闭或有冲突，停止同步。请复制内容后重开。",
                        )),
                )
            })
            .child(div().flex_1().min_h_0().child(self.input.clone()))
    }
}
