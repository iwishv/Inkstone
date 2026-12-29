use super::*;
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use workspace::label;

#[derive(Clone, Copy)]
enum TreeCmd {
    Open,
    Toggle,
    New(Op),
    Path(bool),
    Trash,
    Refresh,
}
fn tree_menu(
    mut m: PopupMenu,
    owner: WeakEntity<Editor>,
    path: PathBuf,
    dir: bool,
    root: bool,
) -> PopupMenu {
    use TreeCmd::*;
    let mut entries = vec![];
    if !root {
        entries.push(if dir {
            ("展开 / 收起", Toggle)
        } else {
            ("打开笔记", Open)
        });
    }
    if dir {
        entries.extend([
            ("新建笔记", New(Op::File)),
            ("新建文件夹", New(Op::Dir)),
            ("刷新目录", Refresh),
        ]);
    }
    entries.push(("复制绝对路径", Path(false)));
    if !root {
        entries.extend([
            ("复制相对路径", Path(true)),
            ("重命名", New(Op::Rename)),
            ("移到废纸篓…", Trash),
        ]);
    }
    for (label, cmd) in entries {
        if matches!(cmd, Trash) {
            m = m.separator();
        }
        let p = path.clone();
        let editor = owner.clone();
        m = m.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
            let _ = editor.update(cx, |s, cx| {
                if s.pending || s.naming.is_some() {
                    return;
                }
                let Some(t) = &mut s.tree else {
                    return;
                };
                if t.verify(&p).is_err() || p.is_dir() != dir || (p == t.root) != root {
                    s.message = "路径已变化，请刷新目录".into();
                    cx.notify();
                    return;
                }
                if let Path(relative) = cmd {
                    let value = if relative {
                        p.strip_prefix(&t.root).unwrap_or(&p)
                    } else {
                        p.as_path()
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        value.to_string_lossy().into_owned(),
                    ));
                    return;
                }
                t.selected = p.clone();
                match cmd {
                    Open => s.load(p.clone(), w, cx),
                    Toggle => {
                        if !t.expanded.remove(&p) {
                            t.expanded.insert(p.clone());
                        }
                        s.refresh(cx);
                    }
                    New(op) => s.begin(op, w, cx),
                    Refresh => s.refresh(cx),
                    Trash => s.trash(w, cx),
                    Path(_) => unreachable!(),
                }
                cx.notify();
            });
        }));
    }
    m
}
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
                if let Err(e) = self.panels.switch(tree.root.clone()) {
                    self.message = format!("无法保存布局：{e}");
                }
                self.tree = Some(tree);
                self.tabs.recent_view = false;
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
        self.tools.writing.focus = false;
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

    pub fn sidebar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let mut bar = div()
            .w(px(width))
            .min_w_0()
            .overflow_hidden()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(ink::sidebar())
            .border_r_1()
            .border_color(ink::line())
            .text_size(px(13.))
            .child(self.side_tabs(cx));
        if self.tabs.recent_view {
            return bar.child(self.recent_list(cx));
        }
        let Some(t) = &self.tree else {
            return bar.child(
                div()
                    .p_2()
                    .text_color(ink::muted())
                    .child(
                        button("打开目录")
                            .on_click(cx.listener(|s, _, w, cx| s.folder(&Folder, w, cx))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .child(platform::hint("选择笔记文件夹开始浏览\n⌘ ⇧ O")),
                    ),
            );
        };
        let short = |p: &PathBuf| {
            if p == &t.root {
                label(&t.root)
            } else {
                p.strip_prefix(&t.root).unwrap_or(p).display().to_string()
            }
        };
        let root = t.root.clone();
        let editor = cx.weak_entity();
        let root_name = label(&t.root);
        let workspace = div()
            .id("workspace")
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .pl_1()
            .text_size(px(13.))
            .child(root_name.clone())
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(root_name.clone()).build(w, cx)
            })
            .on_click(cx.listener(|s, _, _, cx| {
                if let Some(t) = &mut s.tree {
                    t.selected = t.root.clone()
                }
                s.naming = None;
                cx.notify()
            }))
            .context_menu(move |m, _, _| tree_menu(m, editor.clone(), root.clone(), true, true));
        bar = bar.child(
            div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap_1()
                .child(workspace)
                .when(self.naming.is_none(), |d| {
                    d.child(
                        icons::tool("new-note", "新建笔记", false)
                            .on_click(cx.listener(|s, _, w, cx| s.begin(Op::File, w, cx))),
                    )
                    .child(
                        icons::tool("new-folder", "新建文件夹", false)
                            .on_click(cx.listener(|s, _, w, cx| s.begin(Op::Dir, w, cx))),
                    )
                    .child(
                        icons::tool("refresh", "刷新", false)
                            .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                    )
                }),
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
        }
        let mut rows = div().id("files").flex_1().min_h_0().overflow_y_scroll();
        if t.rows.is_empty() {
            rows = rows.child(
                div()
                    .py_3()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("暂无可显示的笔记")),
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
            let target = p.clone();
            let editor = cx.weak_entity();
            rows = rows.child(
                div().id(("tree-menu", i)).child(
                    div()
                        .id(("item", i))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .h(px(28.))
                        .pl(px(7. + 15. * (*depth).min(8) as f32))
                        .relative()
                        .when(*depth > 0, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(px(14. + 15. * (depth - 1).min(7) as f32))
                                    .top_0()
                                    .bottom_0()
                                    .w(px(1.))
                                    .bg(ink::line()),
                            )
                        })
                        .pr_1()
                        .rounded(px(5.))
                        .truncate()
                        .when(path != &t.selected, |d| d.hover(|d| d.bg(ink::hover())))
                        .when(dir, |d| d.font_weight(FontWeight::MEDIUM))
                        .when(path == &t.selected, |d| {
                            d.bg(ink::active())
                                .text_color(ink::accent())
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .child(
                            icons::icon(icon)
                                .size(px(15.))
                                .when(path == &t.selected, |d| d.text_color(ink::accent())),
                        )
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
                        }))
                        .context_menu(move |m, _, _| {
                            tree_menu(m, editor.clone(), target.clone(), dir, false)
                        }),
                ),
            );
        }
        bar.child(rows)
    }
}
