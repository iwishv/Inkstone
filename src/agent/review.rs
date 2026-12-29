use super::*;

pub(super) fn marked_line(text: &str, range: Range<usize>, added: bool) -> StyledText {
    let prefix = if added { "+ " } else { "− " };
    let style = HighlightStyle {
        background_color: Some(rgba(if added { 0x23975a40 } else { 0xe0525238 }).into()),
        ..Default::default()
    };
    let marks = (!range.is_empty())
        .then_some((prefix.len() + range.start..prefix.len() + range.end, style));
    StyledText::new(format!(
        "{prefix}{}",
        if text.is_empty() {
            "（空行）"
        } else {
            text
        }
    ))
    .with_highlights(marks)
}

impl Editor {
    pub(crate) fn inline_review(&self, cx: &mut Context<Self>) -> Option<Div> {
        let a = self.agent.as_ref()?;
        if !a.open || a.setup || a.work.drawer {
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
            .min(b.bottom() - px(345.))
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
            .text_sm()
            .when(a.work.inline && !a.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(a.status.clone()),
                )
            });
        if a.running.is_some() {
            return Some(
                panel
                    .child(if a.edit {
                        "改写中 · Esc 取消"
                    } else {
                        "回答中 · Esc 取消"
                    })
                    .child(
                        div()
                            .id("inline-stream")
                            .max_h(px(90.))
                            .overflow_y_scroll()
                            .child(
                                a.running
                                    .as_ref()
                                    .map(|r| {
                                        r.reply
                                            .chars()
                                            .rev()
                                            .take(320)
                                            .collect::<Vec<_>>()
                                            .into_iter()
                                            .rev()
                                            .collect::<String>()
                                    })
                                    .unwrap_or_default(),
                            ),
                    )
                    .child(Input::new(&a.prompt).h(px(42.)))
                    .child(button("停止").on_click(cx.listener(|s, _, _, cx| {
                        s.ai().stop();
                        cx.notify();
                    }))),
            );
        }
        if a.change.is_some() {
            let i = a.work.part;
            let part = a.work.pieces.get(i)?;
            let old = part.old.as_deref().unwrap_or("");
            let new = part.new.as_deref().unwrap_or("");
            let (removed, inserted) = ui::changed_ranges(old, new);
            panel = panel
                .child(
                    div()
                        .id("rewrite-diff")
                        .max_h(px(130.))
                        .overflow_y_scroll()
                        .when(part.old.is_some(), |d| {
                            d.child(
                                div()
                                    .bg(rgba(0xe0525218))
                                    .text_color(ink::danger())
                                    .child(marked_line(old, removed, false)),
                            )
                        })
                        .when(part.new.is_some(), |d| {
                            d.child(
                                div()
                                    .bg(rgba(0x23975a1a))
                                    .text_color(rgb(0x23975a))
                                    .child(marked_line(new, inserted, true)),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .child(format!(
                            "{}/{}",
                            a.work.pieces[..=i].iter().filter(|p| p.changed()).count(),
                            a.work.pieces.iter().filter(|p| p.changed()).count()
                        ))
                        .child(
                            button("保留原行")
                                .on_click(cx.listener(|s, _, w, cx| s.decide(false, w, cx))),
                        )
                        .child(
                            button("采用此行")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, w, cx| s.decide(true, w, cx))),
                        ),
                );
            if a.work.inline {
                panel = panel
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(button("采用剩余建议").on_click(cx.listener(|s, _, w, cx| {
                                s.accept_ai(w, cx);
                                cx.notify();
                            })))
                            .child(button("取消改写").on_click(cx.listener(|s, _, w, cx| {
                                s.ai().change = None;
                                s.ai().end_inline();
                                w.focus(&s.focus);
                                cx.notify();
                            }))),
                    )
                    .child(crate::locale::tr("回车采用此行 · Esc 取消"))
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button(if a.edit {
                                "切换为提问"
                            } else {
                                "切换为改写"
                            })
                            .on_click(cx.listener(|s, _, w, cx| {
                                let a = s.ai();
                                a.edit = !a.edit;
                                a.prompt.update(cx, |v, cx| v.focus(w, cx));
                                cx.notify();
                            })),
                        )
                        .when(!a.dialogue.is_empty(), |d| {
                            d.child(button("清空问答").on_click(cx.listener(|s, _, _, cx| {
                                s.ai().dialogue.clear();
                                cx.notify();
                            })))
                        }),
                )
                .when(!a.dialogue.is_empty(), |d| {
                    d.child(
                        div()
                            .id("local-conversation")
                            .max_h(px(100.))
                            .overflow_y_scroll()
                            .children(a.dialogue.iter().rev().map(|(q, r)| {
                                div()
                                    .pb_2()
                                    .child(div().text_color(ink::muted()).child(q.clone()))
                                    .child(div().child(r.clone()))
                            })),
                    )
                })
                .child(if !a.dialogue.is_empty() {
                    "附选区与最近 6 轮行内问答 · 关闭即清除"
                } else if !a.edit {
                    "行内提问 · 仅附当前选区，不修改原文"
                } else if a.pinned.as_ref().is_some_and(|p| p.range.is_empty()) {
                    "在光标处生成 · 仅发送要求"
                } else {
                    "改写选区 · 仅发送以下原文和要求"
                })
                .when_some(a.pinned.as_ref(), |d, target| {
                    let original = &target.text[target.range.clone()];
                    d.child(
                        div()
                            .id("inline-original")
                            .max_h(px(if a.dialogue.is_empty() { 76. } else { 26. }))
                            .overflow_y_scroll()
                            .text_color(ink::muted())
                            .child(original.to_string()),
                    )
                })
                .child(Self::prompt_box(a, px(72.), cx))
                .child(
                    div()
                        .flex()
                        .child(button("取消").on_click(cx.listener(|s, _, w, cx| {
                            s.ai().end_inline();
                            w.focus(&s.focus);
                            cx.notify();
                        })))
                        .child(
                            button(if a.edit {
                                "生成建议"
                            } else {
                                "发送问题"
                            })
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
        let reply = diff::compose(&self.ai().work.pieces);
        if reply == change.target.text[change.target.range.clone()].replace("\r\n", "\n") {
            self.ai().end_inline();
            self.ai().status = "已保留原文".into();
            w.focus(&self.focus);
            cx.notify();
            return;
        }
        if !self.buffer_id.same(&change.target.buffer)
            || self.snapshot(cx) != change.target.text
            || self.pending
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            self.ai().status = "原文已变更或正在输入，未覆盖。请重试。".into();
            let a = self.ai();
            a.work.part = a.work.pieces.iter().position(|p| p.changed()).unwrap_or(0);
            self.ai().change = Some(change);
            cx.notify();
            return;
        }
        let replacement = reply.replace("\r\n", "\n").replace('\n', self.newline);
        self.splice_doc(change.target.range, &replacement, w, cx);
        let action = journal::Action::Inline {
            id: self.buffer_id.clone(),
            path: self.path.clone(),
            before: change.target.text,
            after: self.snapshot(cx),
        };
        self.ai().journal.record(action);
        self.ai().end_inline();
        self.ai().status = platform::hint("已应用 · ⌘Z 可撤销");
    }
}
