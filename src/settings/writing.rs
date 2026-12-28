use super::panel::row;
use super::*;

impl Editor {
    fn remember_writing(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = &self.settings.file
            && let Err(e) = self.settings.values.save(path)
        {
            self.message = format!("写作设置未保存：{e}");
        }
        cx.notify();
    }
    pub(crate) fn zoom_text(&mut self, delta: i32, cx: &mut Context<Self>) {
        let v = &mut self.settings.values;
        v.zoom = if delta == 0 {
            100
        } else {
            (v.zoom + delta).clamp(60, 200)
        };
        self.message = format!("正文缩放 {}%", v.zoom);
        self.smooth = None;
        self.follow = true;
        self.remember_writing(cx);
    }
    pub(crate) fn paragraph_focus(&mut self, cx: &mut Context<Self>) {
        let v = &mut self.settings.values;
        v.paragraph_focus = !v.paragraph_focus;
        self.remember_writing(cx);
    }
    pub(super) fn writing_options(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.settings.values;
        let mut pane = div().flex().flex_col().child(
            row().child(crate::locale::tr("段落聚焦")).child(
                button(if v.paragraph_focus {
                    "已开启"
                } else {
                    "已关闭"
                })
                .id("paragraph-focus")
                .on_click(cx.listener(|s, _, _, cx| s.paragraph_focus(cx))),
            ),
        );
        for (i, (title, n, step)) in [
            ("其他段落淡化强度", v.dim, 5),
            ("打字机 · 光标距顶部", v.line_position, 5),
            ("正文缩放", v.zoom, 10),
        ]
        .into_iter()
        .enumerate()
        {
            let adjust = |label: &'static str, d: i32, cx: &mut Context<Self>| {
                button(label)
                    .bg(ink::sidebar())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let v = &mut s.settings.values;
                        match i {
                            0 => v.dim = (v.dim + d).clamp(10, 85),
                            1 => {
                                v.line_position = (v.line_position + d).clamp(35, 65);
                                s.follow = true;
                            }
                            _ => return s.zoom_text(d, cx),
                        }
                        s.remember_writing(cx);
                    }))
            };
            pane = pane.child(
                row().id(("writing-option", i)).child(title).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(adjust("−", -step, cx))
                        .child(div().w(px(68.)).text_center().child(format!("{n}%")))
                        .child(adjust("+", step, cx)),
                ),
            );
        }
        pane
    }
}
