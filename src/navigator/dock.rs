use super::*;

#[derive(Default)]
pub(super) struct Links {
    origin: Option<(PathBuf, PathBuf)>,
    pub(super) items: Vec<Choice>,
    status: String,
    job: Option<Task<()>>,
}

impl Editor {
    pub(crate) fn right_visible(&self) -> bool {
        self.tools.outline || self.nav.links_open || self.show_ai_sidebar()
    }
    pub(crate) fn show_reference(&mut self, links: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.ai_open() && !self.show_ai_sidebar() {
            return;
        }
        // Keep the chat task and the prompt alive while reading references.
        self.hide_chat();
        self.tools.writing.focus = false;
        self.tools.outline = !links;
        self.nav.links_open = links;
        self.nav.dock = Links::default();
        w.focus(&self.focus);
        cx.notify();
    }
    pub(crate) fn toggle_right(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.show_ai_sidebar() {
            self.toggle_ai(false, false, w, cx);
        } else if self.right_visible() {
            self.tools.outline = false;
            self.nav.links_open = false;
            cx.notify();
        } else {
            self.show_reference(false, w, cx);
        }
    }
    fn link_origin(&self) -> Option<(PathBuf, PathBuf)> {
        Some((self.tree.as_ref()?.root.clone(), self.path.clone()?))
    }
    pub(crate) fn prepare_links(&mut self, cx: &mut Context<Self>) {
        if !self.nav.links_open {
            if self.nav.dock.origin.is_some() {
                self.nav.dock = Links::default();
            }
            return;
        }
        let origin = self.link_origin();
        if origin == self.nav.dock.origin {
            return;
        }
        self.nav.dock = Links {
            origin: origin.clone(),
            ..Default::default()
        };
        let Some((root, path)) = origin else {
            return;
        };
        let source = self.snapshot(cx);
        let expected = (root.clone(), path.clone());
        let job = cx.background_executor().spawn(async move {
            catalog(root, Mode::Relations, Some((path, source)), vec![], None)
        });
        self.nav.dock.status = "正在读取目录…".into();
        self.nav.dock.job = Some(cx.spawn(async move |editor, cx| {
            let (items, status) = job.await;
            let _ = editor.update(cx, |s, cx| {
                if s.nav.links_open && s.link_origin() == Some(expected) {
                    s.nav.dock.items = items;
                    s.nav.dock.status = status;
                    cx.notify();
                }
            });
        }));
    }
    fn links_view(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let dock = &self.nav.dock;
        let mut list = div()
            .id("relations-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().p_2().text_xs().text_color(ink::muted()).child(
                if dock.origin.is_none() {
                    "请先打开目录内的笔记".to_string()
                } else {
                    dock.status.clone()
                },
            ));
        for (i, item) in dock.items.iter().enumerate() {
            list = list.child(
                div()
                    .id(("relation", i))
                    .p_2()
                    .rounded_md()
                    .child(div().truncate().child(item.caption.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(ink::muted())
                            .child(item.detail.clone()),
                    )
                    .when(item.path.is_some(), |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(ink::hover()))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let dock = &s.nav.dock;
                                if s.pending || dock.origin != s.link_origin() {
                                    return;
                                }
                                if let Some((root, _)) = &dock.origin
                                    && let Some(path) =
                                        dock.items.get(i).and_then(|it| it.path.as_ref())
                                    && let Some(name) =
                                        path.strip_prefix(root).ok().and_then(Path::to_str)
                                    && let Ok(file) = agent::work::resolve(root, name)
                                    && file.is_file()
                                {
                                    s.load(file, w, cx);
                                } else {
                                    s.show_reference(true, w, cx);
                                }
                            }))
                    }),
            );
        }
        list
    }
    pub(crate) fn right_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let ai = self.show_ai_sidebar();
        let tabs = div()
            .id("dock-tabs")
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(px(36.))
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(ink::line())
            .child(
                icons::tool("outline", "大纲", self.tools.outline)
                    .on_click(cx.listener(|s, _, w, cx| s.show_reference(false, w, cx))),
            )
            .child(
                icons::tool("agent", "AI 助手", ai).on_click(cx.listener(|s, _, w, cx| {
                    if !s.show_ai_sidebar() {
                        s.toggle_ai(false, false, w, cx)
                    }
                })),
            )
            .child(
                icons::tool("links", "双向链接", self.nav.links_open)
                    .on_click(cx.listener(|s, _, w, cx| s.show_reference(true, w, cx))),
            )
            .child(div().flex_1())
            .when(self.nav.links_open, |d| {
                d.child(
                    icons::tool("refresh", "刷新", false)
                        .on_click(cx.listener(|s, _, w, cx| s.show_reference(true, w, cx))),
                )
            })
            .child(
                icons::tool("close", "关闭", false)
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_right(w, cx))),
            );
        div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(ink::sidebar())
            .text_size(px(13.))
            .child(tabs)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(!ai, |d| d.p_2())
                    .map(|d| {
                        if ai {
                            d.child(self.ai_panel(width, cx))
                        } else if self.nav.links_open {
                            d.child(self.links_view(cx))
                        } else {
                            d.child(self.outline_view(cx))
                        }
                    }),
            )
    }
}
