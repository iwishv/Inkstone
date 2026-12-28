use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TitleAction {
    Find,
    Source,
    Open,
    Save,
    Agent,
}
use self::TitleAction::{Agent, Find, Open, Save, Source};
pub(super) fn defaults() -> Vec<(TitleAction, bool)> {
    [Find, Source, Open, Save, Agent]
        .into_iter()
        .map(|a| (a, true))
        .collect()
}
impl Values {
    pub(crate) fn visible_actions(&self) -> impl Iterator<Item = TitleAction> + '_ {
        self.title_actions
            .iter()
            .filter_map(|&(a, show)| show.then_some(a))
    }
}
impl Editor {
    pub(super) fn title_preferences(&self, cx: &mut Context<Self>) -> Div {
        let items = &self.settings.values.title_actions;
        let mut list = div().child(panel::section("标题栏右侧 · 目录和设置固定保留"));
        for (i, &(item, show)) in items.iter().enumerate() {
            let label = match item {
                Find => "查找",
                Source => "源码 / 预览",
                Open => "打开",
                Save => "保存",
                Agent => "AI 助手",
            };
            let move_to = |text: &'static str, to: usize, cx: &mut Context<Self>| {
                button(text).on_click(cx.listener(move |s, _, w, cx| {
                    s.settings.values.title_actions.swap(i, to);
                    s.apply_settings(w, cx);
                }))
            };
            list = list.child(
                panel::row()
                    .id(("title-item", i))
                    .child(div().flex_1().child(crate::locale::tr(label)))
                    .child(move_to("↑", i.saturating_sub(1), cx))
                    .child(move_to("↓", (i + 1).min(items.len() - 1), cx))
                    .child(
                        button(if show { "显示中" } else { "已隐藏" })
                            .when(show, |d| d.bg(ink::active()))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.settings.values.title_actions[i].1 = !show;
                                s.apply_settings(w, cx);
                            })),
                    ),
            );
        }
        list.child(
            button("恢复工具栏默认布局").on_click(cx.listener(|s, _, w, cx| {
                s.settings.values.title_actions = defaults();
                s.apply_settings(w, cx);
            })),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{TitleAction, Values};
    #[test]
    fn title_order_and_visibility_survive_restart() {
        let mut v = Values::default();
        v.title_actions.swap(0, 3);
        v.title_actions[1].1 = false;
        let loaded: Values = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(
            loaded.visible_actions().collect::<Vec<_>>(),
            [
                TitleAction::Save,
                TitleAction::Open,
                TitleAction::Find,
                TitleAction::Agent
            ]
        );
    }
}
