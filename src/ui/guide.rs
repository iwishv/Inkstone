use super::*;
use crate::locale::tr;

const CARDS: [(&str, &str); 4] = [
    (
        "欢迎使用墨页",
        "打开 Markdown 文件或目录。笔记保留在原位置，按 ⌘S 保存。",
    ),
    (
        "直接在正文中写作",
        "点击段落编辑，按 Esc 恢复排版。选中文字后可加粗，输入 / 插入表格或公式。",
    ),
    (
        "保留工作进度",
        "在设置的更新与维护中保存工作区快照，恢复标签、光标和分屏。快照不备份正文。",
    ),
    (
        "按需使用 AI",
        "按 ⌘J 打开助手。发送前检查模型和范围，Agent 模式可发送目录内容。按 ⌘K 行内提问或改写。",
    ),
];

fn first_run(root: &std::path::Path) -> bool {
    [
        "guide.done",
        "preferences.json",
        "session.json",
        "Recovery",
        "workspaces.json",
    ]
    .iter()
    .all(|name| matches!(root.join(name).try_exists(), Ok(false)))
}
impl Editor {
    pub(crate) fn start_guide(&mut self) {
        if !cfg!(any(test, feature = "layout-test"))
            && platform::data_path("guide.done").is_some_and(|p| p.parent().is_some_and(first_run))
        {
            self.settings.guide = Some(0);
        }
    }
    fn end_guide(&mut self, cx: &mut Context<Self>) {
        self.settings.guide = None;
        if !cfg!(any(test, feature = "layout-test"))
            && let Some(file) = platform::data_path("guide.done")
            && let Some(dir) = file.parent()
            && platform::private_dir(dir).is_ok()
        {
            let _ = std::fs::File::create_new(file);
        }
        cx.notify();
    }
    pub(super) fn guide_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let i = self.settings.guide?;
        let (title, description) = *CARDS.get(i)?;
        let last = i + 1 == CARDS.len();
        Some(
            div()
                .absolute()
                .top(px(54.))
                .right(px(18.))
                .w(px(370.))
                .occlude()
                .shadow_lg()
                .rounded_lg()
                .bg(ink::paper())
                .border_1()
                .border_color(ink::line())
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr(title)),
                        )
                        .child(div().text_xs().text_color(ink::muted()).child(format!(
                            "{} / {}",
                            i + 1,
                            CARDS.len()
                        ))),
                )
                .child(div().text_sm().child(platform::hint(tr(description))))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(!last, |d| {
                            d.child(
                                button("跳过").on_click(cx.listener(|s, _, _, cx| s.end_guide(cx))),
                            )
                        })
                        .child(div().flex_1())
                        .when(i > 0, |d| {
                            d.child(button("上一步").on_click(cx.listener(move |s, _, _, cx| {
                                s.settings.guide = Some(i.saturating_sub(1));
                                cx.notify();
                            })))
                        })
                        .child(
                            button(if last { "开始写作" } else { "下一步" })
                                .bg(ink::active())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if last {
                                        s.end_guide(cx);
                                    } else {
                                        s.settings.guide = Some(i + 1);
                                        cx.notify();
                                    }
                                })),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn guide_respects_existing_profile() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::first_run(dir.path()));
        std::fs::write(dir.path().join("preferences.json"), "{}").unwrap();
        assert!(!super::first_run(dir.path()));
    }
}
