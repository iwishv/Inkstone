use super::*;
use shortcuts::KEYS;

const ACTIONS: &[(&str, &str)] = &[
    ("undo", "fmt-undo"),
    ("redo", "fmt-redo"),
    ("paragraph", "fmt-paragraph"),
    ("h1", "fmt-h1"),
    ("h2", "fmt-h2"),
    ("h3", "fmt-h3"),
    ("bold", "fmt-bold"),
    ("italic", "fmt-italic"),
    ("strike", "fmt-strike"),
    ("code", "fmt-code"),
    ("math", "fmt-math"),
    ("link", "links"),
    ("quote", "fmt-quote"),
    ("bullets", "fmt-bullets"),
    ("numbers", "fmt-numbers"),
    ("task", "fmt-task"),
];

pub(super) fn defaults() -> Vec<(String, bool)> {
    ACTIONS
        .iter()
        .map(|(id, _)| (id.to_string(), true))
        .collect()
}
fn label(id: &str) -> &'static str {
    match id {
        "undo" => "撤销",
        "redo" => "重做",
        _ => KEYS.iter().find(|b| b.id == id).unwrap().label,
    }
}
impl Values {
    pub(super) fn normalize_bar(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.format_actions
            .retain(|(id, _)| ACTIONS.iter().any(|(k, _)| k == id) && seen.insert(id.clone()));
        self.format_actions
            .extend(defaults().into_iter().filter(|(id, _)| !seen.contains(id)));
    }
}
impl Editor {
    pub(crate) fn format_bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let v = &self.settings.values;
        let mut bar = div()
            .id("markdown-bar")
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .h(px(35.))
            .flex_shrink_0()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(ink::line())
            .bg(ink::sidebar());
        for (name, show) in &v.format_actions {
            if !show {
                continue;
            }
            let Some(&(id, glyph)) = ACTIONS.iter().find(|(id, _)| id == name) else {
                continue;
            };
            let key = KEYS.iter().find(|b| b.id == id);
            let hint = match key {
                Some(b) => format!(
                    "{}  {}",
                    crate::locale::tr(b.label),
                    shortcuts::display(b.key(v))
                ),
                None => crate::locale::tr(label(id)).to_string(),
            };
            bar = bar.child(
                div()
                    .id(id)
                    .size(px(27.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(ink::muted())
                    .hover(|d| d.bg(ink::hover()).text_color(ink::accent()))
                    .child(crate::ui::icons::icon(glyph))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                    })
                    .on_mouse_down(MouseButton::Left, |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.tools.open || s.pending || s.raw {
                            return;
                        }
                        w.focus(&s.focus);
                        if let Some(b) = key {
                            s.run_format(b, w, cx);
                        } else {
                            s.travel_edits(id == "redo", 1, w, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        bar
    }
    pub(super) fn format_preferences(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.settings.values;
        let mut list =
            div().child(panel::section("Markdown 格式工具栏")).child(
                panel::row()
                    .child(
                        button(if v.format_enabled {
                            "已开启"
                        } else {
                            "已关闭"
                        })
                        .id("bar-toggle")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.settings.values.format_enabled = !s.settings.values.format_enabled;
                            s.apply_settings(w, cx);
                        })),
                    )
                    .child(button("恢复默认").id("bar-reset").on_click(cx.listener(
                        |s, _, w, cx| {
                            s.settings.values.format_enabled = true;
                            s.settings.values.format_actions = defaults();
                            s.apply_settings(w, cx);
                        },
                    ))),
            );
        for (i, (id, show)) in v.format_actions.iter().enumerate() {
            let shift = |name: &'static str, j: usize, cx: &mut Context<Self>| {
                button(name).on_click(cx.listener(move |s, _, w, cx| {
                    s.settings.values.format_actions.swap(i, j);
                    s.apply_settings(w, cx);
                }))
            };
            list = list.child(
                panel::row()
                    .id(("format-item", i))
                    .child(div().flex_1().child(crate::locale::tr(label(id))))
                    .child(shift("↑", i.saturating_sub(1), cx))
                    .child(shift("↓", (i + 1).min(v.format_actions.len() - 1), cx))
                    .child(
                        button(if *show { "显示中" } else { "已隐藏" })
                            .when(*show, |d| d.bg(ink::active()))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let visible = &mut s.settings.values.format_actions[i].1;
                                *visible = !*visible;
                                s.apply_settings(w, cx);
                            })),
                    ),
            );
        }
        list
    }
}
#[cfg(test)]
#[core::prelude::v1::test]
fn format_actions_upgrade_and_roundtrip() {
    use gpui::AssetSource;
    for (_, symbol) in ACTIONS {
        assert!(crate::ui::icons::Icons.load(symbol).unwrap().is_some());
    }
    let mut v: Values = serde_json::from_str("{}").unwrap();
    assert!(v.format_enabled);
    v.format_actions = vec![
        ("bold".into(), false),
        ("unknown".into(), true),
        ("bold".into(), true),
    ];
    v.normalize_bar();
    assert_eq!(v.format_actions.len(), ACTIONS.len());
    for (id, _) in &v.format_actions {
        assert!(!label(id).is_empty());
    }
    let saved: Values = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
    assert_eq!(saved.format_actions[0], ("bold".into(), false));
}
