use super::*;

impl Editor {
    pub(crate) fn inline_review(&self, cx: &mut Context<Self>) -> Option<Div> {
        let a = self.agent.as_ref()?;
        if !a.open || a.setup || a.work.drawer || self.settings.open {
            return None;
        }
        if !a.work.inline && a.change.is_none() {
            return None;
        }
        let b = self.sheet.bounds();
        let width = (b.size.width - px(20.)).min(px(540.)).max(px(210.));
        let y = self
            .tools
            .anchor
            .map(|p| p.y + px(38.))
            .unwrap_or(b.top() + px(12.))
            .min(b.bottom() - px(230.))
            .max(b.top());
        let mut panel = div()
            .absolute()
            .left(b.left() + px(10.))
            .top(y)
            .w(width)
            .p_3()
            .rounded_lg()
            .shadow_md()
            .bg(ink::paper())
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm();
        if a.running.is_some() {
            return Some(
                panel
                    .child("改写中 · Esc 取消")
                    .child(Input::new(&a.prompt).h(px(42.))),
            );
        }
        if a.change.is_some() {
            let i = a.work.part;
            let (old, new) = a.work.pieces.get(i)?;
            panel = panel
                .child(
                    div()
                        .id("rewrite-diff")
                        .max_h(px(130.))
                        .overflow_y_scroll()
                        .child(div().text_color(ink::danger()).child(format!("− {old}")))
                        .child(div().text_color(ink::accent()).child(format!("+ {new}"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .child(format!("{}/{}", i + 1, a.work.pieces.len()))
                        .child(
                            button("保留原段")
                                .on_click(cx.listener(|s, _, w, cx| s.decide(false, w, cx))),
                        )
                        .child(
                            button("采用此段")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, w, cx| s.decide(true, w, cx))),
                        ),
                );
            if a.work.inline {
                panel = panel
                    .child("回车采用此段 · Esc 取消 · 输入新要求继续修改")
                    .child(Self::prompt_box(a, px(55.), cx))
                    .child(button("继续调整").on_click(cx.listener(|s, _, w, cx| {
                        if s.ai().prompt.read(cx).value().trim().is_empty() {
                            s.ai().prompt.update(cx, |v, cx| v.focus(w, cx));
                        } else {
                            s.submit_prompt(w, cx);
                        }
                    })));
            }
        } else {
            panel = panel
                .child("改写选区 · 输入要求")
                .child(Self::prompt_box(a, px(72.), cx))
                .child(
                    div()
                        .flex()
                        .child(button("取消").on_click(cx.listener(|s, _, w, cx| {
                            s.ai().work.inline = false;
                            w.focus(&s.focus);
                            cx.notify();
                        })))
                        .child(
                            button("生成建议")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, w, cx| s.submit_prompt(w, cx))),
                        ),
                );
        }
        Some(panel)
    }
    pub(super) fn accept_ai(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.ai().change.take() else {
            return;
        };
        if self.snapshot(cx) != change.target.text
            || self.pending
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            self.ai().status = "原文已变更或正在输入，未覆盖。请重试。".into();
            self.ai().change = Some(change);
            return;
        }
        let replacement = change
            .reply
            .replace("\r\n", "\n")
            .replace('\n', self.newline);
        self.splice_doc(change.target.range, &replacement, w, cx);
        self.ai().work.inline = false;
        self.ai().status = platform::hint("已应用 · ⌘Z 可撤销");
    }
}
