use super::*;

use gpui_component::{
    InteractiveElementExt,
    menu::{ContextMenuExt, PopupMenuItem},
};
impl Editor {
    fn tab_id(&self, i: usize) -> Option<&split::Buffer> {
        if i == self.tabs.index {
            Some(&self.buffer_id)
        } else {
            self.tabs
                .parked
                .get(i - usize::from(i > self.tabs.index))
                .map(|t| &t.id)
        }
    }
    pub(super) fn tab_drag(&self, i: usize, name: String) -> DragTab {
        DragTab(i, name, self.tab_id(i).unwrap().clone())
    }
    pub(crate) fn valid_drag(&self, d: &DragTab) -> bool {
        !self.pending && self.tab_id(d.0).is_some_and(|id| id.same(&d.2))
    }
    pub(super) fn drop_tab(&mut self, d: &DragTab, to: usize, cx: &mut Context<Self>) {
        if self.valid_drag(d) && (d.0 < self.tabs.pinned) == (to < self.tabs.pinned) {
            self.tabs.reorder(d.0, to);
            self.persist(cx);
            cx.notify();
        }
    }
    pub(crate) fn tab_strip(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("tabs")
            .flex()
            .flex_initial()
            .min_w_0()
            .gap_1()
            .overflow_x_scroll()
            .track_scroll(&self.tabs.strip);
        for i in 0..=self.tabs.parked.len() {
            let pinned = i < self.tabs.pinned;
            let weak = cx.weak_entity();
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
            let drag = self.tab_drag(i, name.clone());
            let full_name = name.clone();
            list = list.child(
                div()
                    .id(("tab", i))
                    .flex()
                    .w(px(172.))
                    .min_w(px(88.))
                    .h(px(28.))
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(ink::muted())
                    .hover(|d| d.bg(ink::hover()))
                    .when(current, |d| {
                        d.bg(ink::active())
                            .text_color(ink::text())
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_double_click(|_, _, cx| cx.stop_propagation())
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(full_name.clone()).build(w, cx)
                    })
                    .drag_over::<DragTab>(move |d, t, _, _| {
                        if t.0 == i {
                            return d;
                        }
                        let d = d.bg(ink::active()).border_color(ink::accent());
                        if t.0 < i {
                            d.border_r_2()
                        } else {
                            d.border_l_2()
                        }
                    })
                    .when(!current, |d| {
                        d.drag_over::<editor::smart::DragBlock>(|d, _, _, _| {
                            d.bg(ink::active()).border_b_2().border_color(ink::accent())
                        })
                        .on_drop(cx.listener(
                            move |s, block: &editor::smart::DragBlock, w, cx| {
                                s.drop_block_on_tab(block, i, w, cx)
                            },
                        ))
                    })
                    .on_drag(drag, |info, _, _, cx| cx.new(|_| info.clone()))
                    .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<DragTab>, w, cx| {
                        if e.drag(cx).0 != i || !s.valid_drag(e.drag(cx)) {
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
                        s.drop_tab(t, i, cx);
                    }))
                    .when(dirty, |d| {
                        d.child(
                            div()
                                .size(px(6.))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(ink::accent()),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(name)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, _, w, cx| s.switch(i, w, cx)),
                            ),
                    )
                    .when(pinned, |d| d.child(icons::icon("pin").size(px(13.))))
                    .when(!pinned, |d| {
                        d.child(
                            div()
                                .id(("close", i))
                                .flex_shrink_0()
                                .rounded_sm()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(19.))
                                .hover(|d| d.bg(ink::hover()))
                                .child(icons::icon("close").size(px(13.)))
                                .on_click(cx.listener(move |s, _, w, cx| s.close_at(i, w, cx))),
                        )
                    })
                    .context_menu(move |mut menu, _, _| {
                        for (action, title) in [
                            (
                                0,
                                if pinned {
                                    "取消固定标签"
                                } else {
                                    "固定标签"
                                },
                            ),
                            (3, "在独立窗口编辑"),
                            (1, "关闭其他标签"),
                            (2, "重新打开关闭的标签"),
                        ] {
                            let weak = weak.clone();
                            menu =
                                menu.item(PopupMenuItem::new(title).on_click(move |_, w, cx| {
                                    let _ = weak.update(cx, |s, cx| match action {
                                        0 => s.pin_tab(i, cx),
                                        1 => s.close_others(i, w, cx),
                                        3 => s.open_split(Some(i), 2, w, cx),
                                        _ => s.reopen_tab(w, cx),
                                    });
                                }));
                        }
                        menu
                    }),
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
                icons::tool("add", "新建标签", false)
                    .on_click(cx.listener(|s, _, w, cx| s.new_tab(w, cx))),
            )
    }
}
#[derive(Clone)]
pub(crate) struct DragTab(pub usize, String, split::Buffer);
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
