use super::*;
use workspace::label;
#[derive(Clone, Copy, PartialEq)]
pub enum Op {
    File,
    Dir,
    Rename,
}
impl Editor {
    pub fn folder(&mut self, _: &Folder, w: &mut Window, cx: &mut Context<Self>) {
        self.pick(true, w, cx);
    }
    pub fn open_folder(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        match Tree::open(path) {
            Ok(tree) => {
                self.message = match tree.remember() {
                    Ok(()) => "已打开目录".into(),
                    Err(e) => format!("无法记住目录：{e}"),
                };
                if self.tree.as_ref().is_none_or(|old| old.root != tree.root)
                    && let Some(agent) = self.agent.as_mut()
                {
                    agent.clear();
                }
                self.tree = Some(tree);
                self.tabs.recent_view = false;
                self.tools.outline = false;
                self.visible = true;
                self.naming = None;
                w.focus(&self.focus);
            }
            Err(e) => self.message = e.to_string(),
        }
        cx.notify();
    }
    pub fn sidebar_toggle(&mut self, _: &Sidebar, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = self.tools.writing.focus || !self.visible;
        self.tools.writing.focus=false;
        if self.naming.take().is_some() {
            w.focus(&self.focus)
        }
        cx.notify()
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = &mut self.tree {
            if let Err(e) = t.refresh() {
                self.message = format!("读取目录失败：{e}")
            }
        }
        cx.notify()
    }
    fn begin(&mut self, op: Op, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &self.tree else { return };
        let (target, value) = if op == Op::Rename {
            if t.selected == t.root {
                return;
            }
            (t.selected.clone(), label(&t.selected))
        } else {
            (t.parent(), String::new())
        };
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(value)
                .placeholder(if op == Op::Dir {
                    "文件夹名称"
                } else {
                    "名称"
                })
        });
        cx.subscribe_in(&field, w, |s, _, ev: &InputEvent, w, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                s.apply_name(w, cx)
            }
        })
        .detach();
        field.update(cx, |input, cx| input.focus(w, cx));
        self.naming = Some((op, target, field));
        cx.notify()
    }
    fn apply_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((op, target, field)) = self.naming.clone() else {
            return;
        };
        let name = field.read(cx).value();
        let Some(t) = &mut self.tree else { return };
        let result = if op == Op::Rename {
            t.rename(&target, &name)
        } else {
            t.create(&target, &name, op == Op::Dir)
        };
        let new = match result {
            Ok(path) => path,
            Err(e) => {
                self.message = if e.kind() == std::io::ErrorKind::AlreadyExists {
                    "名称已存在，请换一个名称".into()
                } else {
                    e.to_string()
                };
                cx.notify();
                return;
            }
        };
        if op == Op::Rename {
            let moved = |p: &PathBuf| match p.strip_prefix(&target) {
                Ok(rest) if rest.as_os_str().is_empty() => new.clone(),
                Ok(rest) => new.join(rest),
                Err(_) => p.clone(),
            };
            t.expanded = t.expanded.iter().map(moved).collect();
            self.path = self.path.as_ref().map(moved);
            self.tabs.rename(moved);
        } else {
            t.expanded.insert(target);
        }
        t.selected = new.clone();
        self.naming = None;
        self.message = format!(
            "已{}：{}",
            if op == Op::Rename { "改名" } else { "创建" },
            label(&new)
        );
        w.focus(&self.focus);
        self.refresh(cx);
        if op == Op::File {
            self.load(new, w, cx);
            self.edit(0, false, w, cx);
        }
    }
    fn trash(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &mut self.tree else { return };
        let path = t.selected.clone();
        if path == t.root {
            return;
        }
        let current = self.path.as_ref().is_some_and(|p| p.starts_with(&path));
        if self.tabs.under(&path) {
            self.message = "请先关闭该路径下的其他标签".into();
            cx.notify();
            return;
        }
        if current && self.dirty {
            self.message = "请先保存当前笔记，再移到废纸篓".into();
            cx.notify();
            return;
        }
        let warning = if path.is_dir() {
            "整个目录（包括未显示的文件）"
        } else {
            "文件"
        };
        if rfd::MessageDialog::new()
            .set_title("墨页")
            .set_description(format!("将{warning}移到废纸篓？\n{}", path.display()))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
        {
            return;
        }
        if let Err(e) = t.trash(&path) {
            self.message = e.to_string();
            cx.notify();
            return;
        }
        t.selected = t.root.clone();
        t.expanded.retain(|p| !p.starts_with(&path));
        self.tabs.forget(&path);
        if current {
            if let Some(ai) = &mut self.agent {
                ai.reset_document(w, cx);
            }
            self.tabs.stats = None;
            self.tools.close();
            self.path = None;
            self.active = None;
            self.live = None;
            self.raw = false;
            self.doc.clear();
            self.history = Default::default();
            self.span = None;
            self.saved.clear();
            self.blocks = blocks("");
            self.formulas = Default::default();
            w.focus(&self.focus);
        }
        self.message = "已移到废纸篓".into();
        self.refresh(cx);
    }

    pub fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = div()
            .w(px(248.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(ink::sidebar())
            .border_r_1()
            .border_color(ink::line())
            .text_sm()
            .child(self.side_tabs(cx));
        if self.tabs.recent_view {
            return bar.child(self.recent_list(cx));
        }
        if self.tools.outline {
            return bar.child(self.outline_view(cx));
        }
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    button("打开目录")
                        .on_click(cx.listener(|s, _, w, cx| s.folder(&Folder, w, cx))),
                )
                .when(self.tree.is_some(), |d| {
                    d.child(button("刷新").on_click(cx.listener(|s, _, _, cx| s.refresh(cx))))
                }),
        );
        let Some(t) = &self.tree else {
            return bar.child(
                div()
                    .p_2()
                    .text_color(ink::muted())
                    .child(platform::hint("选择笔记文件夹开始浏览\n⌘ ⇧ O")),
            );
        };
        let short = |p: &PathBuf| {
            if p == &t.root {
                label(&t.root)
            } else {
                p.strip_prefix(&t.root).unwrap_or(p).display().to_string()
            }
        };
        bar = bar.child(
            div()
                .id("workspace")
                .cursor_pointer()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .py_2()
                .child(format!("▾  {}", label(&t.root)))
                .on_click(cx.listener(|s, _, _, cx| {
                    if let Some(t) = &mut s.tree {
                        t.selected = t.root.clone()
                    }
                    s.naming = None;
                    cx.notify()
                })),
        );
        if let Some((op, p, input)) = &self.naming {
            let title = match op {
                Op::File => "新建笔记",
                Op::Dir => "新建文件夹",
                Op::Rename => "重命名",
            };
            bar = bar
                .child(div().truncate().child(format!("{title} · {}", short(p))))
                .child(Input::new(input))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button("确定").on_click(cx.listener(|s, _, w, cx| s.apply_name(w, cx))),
                        )
                        .child(button("取消").on_click(cx.listener(|s, _, w, cx| {
                            s.naming = None;
                            w.focus(&s.focus);
                            cx.notify()
                        }))),
                );
        } else {
            bar = bar.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button("＋ 笔记")
                            .on_click(cx.listener(|s, _, w, cx| s.begin(Op::File, w, cx))),
                    )
                    .child(
                        button("＋ 文件夹")
                            .on_click(cx.listener(|s, _, w, cx| s.begin(Op::Dir, w, cx))),
                    ),
            );
        }
        let mut rows = div().id("files").flex_1().min_h_0().overflow_y_scroll();
        if t.rows.is_empty() {
            rows = rows.child(
                div()
                    .py_3()
                    .text_color(ink::muted())
                    .child("暂无可显示的笔记"),
            )
        }
        for (i, (path, is_dir, depth)) in t.rows.iter().enumerate() {
            let icon = if !is_dir {
                "file"
            } else if t.expanded.contains(path) {
                "down"
            } else {
                "right"
            };
            let p = path.clone();
            let dir = *is_dir;
            rows = rows.child(
                div()
                    .id(("item", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .py_1()
                    .pl(px(8. + 14. * (*depth).min(8) as f32))
                    .pr_1()
                    .rounded_md()
                    .truncate()
                    .hover(|d| d.bg(ink::hover()))
                    .when(path == &t.selected, |d| {
                        d.bg(ink::active()).text_color(ink::accent())
                    })
                    .child(icons::icon(icon))
                    .child(div().flex_1().min_w_0().truncate().child(label(path)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let Some(t) = &mut s.tree else { return };
                        if let Err(e) = t.verify(&p) {
                            s.message = e.to_string();
                            cx.notify();
                            return;
                        }
                        s.naming = None;
                        if dir {
                            t.selected = p.clone();
                            if !t.expanded.remove(&p) {
                                t.expanded.insert(p.clone());
                            }
                            s.refresh(cx);
                        } else if s.path.as_ref() == Some(&p) {
                            t.selected = p.clone();
                            cx.notify()
                        } else {
                            s.load(p.clone(), w, cx)
                        }
                    })),
            );
        }
        bar.child(rows)
            .when(t.selected != t.root && self.naming.is_none(), |d| {
                d.child(div().truncate().text_xs().child(short(&t.selected)))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("重命名").on_click(
                                    cx.listener(|s, _, w, cx| s.begin(Op::Rename, w, cx)),
                                ),
                            )
                            .child(
                                button("移到废纸篓")
                                    .text_color(ink::danger())
                                    .on_click(cx.listener(|s, _, w, cx| s.trash(w, cx))),
                            ),
                    )
            })
    }
}
