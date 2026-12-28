use super::*;
mod chat;
mod setup;
const NEXUS: usize = 0;
const NEXUS_SITE: &str = "https://nexusapi.dpdns.org/";

fn nexus_link() -> Stateful<Div> {
    pill("访问 Nexus ↗", true).on_click(|_, _, cx| cx.open_url(NEXUS_SITE))
}

fn line() -> Div {
    div().flex().items_center().gap_1().flex_wrap()
}
fn stack() -> Div {
    div().flex().flex_col().gap_2().min_w_0()
}
fn pill(title: &'static str, active: bool) -> Stateful<Div> {
    button(title)
        .px_2()
        .text_xs()
        .when(active, |d| d.bg(ink::active()))
}
fn bubble(label: &str, text: &str) -> Div {
    stack()
        .w_full()
        .flex_shrink_0()
        .p_2()
        .rounded_md()
        .bg(ink::paper())
        .child(
            div()
                .text_xs()
                .text_color(ink::muted())
                .child(label.to_owned()),
        )
        .child(div().w_full().child(text.to_owned()))
}
#[cfg(test)]
fn delta<'a>(old: &'a str, new: &'a str) -> (&'a str, &'a str) {
    let (a, b) = changed_ranges(old, new);
    (&old[a], &new[b])
}
pub(super) fn changed_ranges(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    use unicode_segmentation::UnicodeSegmentation;
    let head: usize = old
        .graphemes(true)
        .zip(new.graphemes(true))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    let (old, new) = (&old[head..], &new[head..]);
    let tail: usize = old
        .graphemes(true)
        .rev()
        .zip(new.graphemes(true).rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    (head..head + old.len() - tail, head..head + new.len() - tail)
}

impl Editor {
    pub(crate) fn ai_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let busy = a.running.is_some();
        let history = a.work.drawer && a.work.history_input.is_some();
        let tools = a.work.drawer && !history;
        let action = |label, active| pill(label, active).when(width < 330., |d| d.px_1());
        let head = line()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("AI 助手"),
            )
            .when(
                !a.setup && !busy && a.change.is_none() && a.plan.is_none(),
                |d| {
                    d.child(
                        action("工具", tools).on_click(cx.listener(move |s, _, w, cx| {
                            let a = s.ai();
                            a.work.drawer = !tools;
                            a.work.pending_call = None;
                            a.work.history_input = None;
                            a.menu = None;
                            if a.work.query.is_none() {
                                a.work.query = Some(cx.new(|cx| {
                                    InputState::new(w, cx).placeholder("名称、搜索词或目标文件.md")
                                }));
                            }
                            cx.notify();
                        })),
                    )
                    .child(action("历史", history).on_click(cx.listener(|s, _, w, cx| {
                        let a = s.ai();
                        a.menu = None;
                        a.work.toggle_history(w, cx);
                        cx.notify();
                    })))
                    .child(action("新对话", false).on_click(cx.listener(|s, _, w, cx| {
                        s.ai().new_chat(w, cx);
                        cx.notify();
                    })))
                    .child(action("配置", false).on_click(cx.listener(|s, _, w, cx| {
                        let i = s.ai().config.provider;
                        s.ai().menu = None;
                        s.ai().configure(i, w, cx);
                        cx.notify();
                    })))
                },
            )
            .child(
                action("×", false)
                    .text_lg()
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_ai(false, false, w, cx))),
            );
        let body = if a.setup {
            self.ai_setup(cx)
        } else if a.work.drawer {
            self.work_panel(cx)
        } else {
            self.ai_chat(cx)
        };
        stack()
            .w(px(width))
            .min_w_0()
            .overflow_hidden()
            .h_full()
            .flex_shrink_0()
            .bg(ink::sidebar())
            .text_sm()
            .border_l_1()
            .border_color(ink::line())
            .p_3()
            .child(head)
            .child(body)
            .when(!a.setup && !a.work.drawer && a.usage.context > 0, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(a.usage.label(busy)),
                )
            })
            .when(!a.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(a.status.clone()),
                )
            })
    }
}
#[cfg(test)]
mod tests {
    use super::delta;
    #[test]
    fn unicode_diff() {
        assert_eq!(delta("墨页🍎好", "墨页🌿好"), ("🍎", "🌿"));
        assert_eq!(delta("书", "新书"), ("", "新"));
        let (a, b) = super::changed_ranges("同👩‍💻尾", "同👨‍💻尾");
        assert_eq!(&"同👩‍💻尾"[a], "👩‍💻");
        assert_eq!(&"同👨‍💻尾"[b], "👨‍💻");
    }
}
