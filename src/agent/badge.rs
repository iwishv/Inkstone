use super::*;

#[derive(Clone)]
pub(crate) struct ModelBadge {
    label: String,
    hint: String,
    configured: bool,
}

impl ModelBadge {
    // Keep the full assistant (including conversation history) lazy.
    pub(crate) fn load() -> Self {
        Self::from_config(&Config::read(), None)
    }

    fn from_config(config: &Config, connected: Option<bool>) -> Self {
        let profile = config.profile();
        let provider = config.provider;
        let service = SERVICES[provider].0;
        let model = profile
            .models
            .get(config.model)
            .map(|s| s.trim())
            .unwrap_or("");
        let missing = if model.is_empty() {
            Some("未配置")
        } else if provider == CHATGPT && connected == Some(false) {
            Some("未登录")
        } else if provider != CHATGPT && profile.base.trim().is_empty() {
            Some("缺地址")
        } else if provider < 5 && !profile.key {
            Some("缺密钥")
        } else {
            None
        };
        let detail = if model.is_empty() {
            service.to_owned()
        } else {
            format!("{service} · {model}")
        };
        match missing {
            Some(reason) => Self {
                label: format!("AI {reason}"),
                hint: format!("{detail} · {reason}，点击配置"),
                configured: false,
            },
            None => Self {
                label: if model == "自动" {
                    format!("{service} · 自动")
                } else {
                    format!("AI · {model}")
                },
                hint: format!("对话模型：{detail} · 点击切换（未检测连通性）"),
                configured: true,
            },
        }
    }
}

impl Editor {
    pub(crate) fn model_badge(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let badge = self.agent.as_ref().map_or_else(
            || self.initial_model.clone(),
            |a| ModelBadge::from_config(&a.config, a.connected),
        );
        let color = if badge.configured {
            ink::accent()
        } else {
            ink::muted()
        };
        div()
            .id("chat-model-status")
            .flex()
            .items_center()
            .gap_1()
            .max_w((window.viewport_size().width * 0.2).min(px(254.)))
            .flex_shrink_0()
            .px_1()
            .rounded(px(4.))
            .text_color(ink::muted())
            .cursor_pointer()
            .hover(|d| d.bg(ink::hover()))
            .child(
                div()
                    .size(px(6.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(color)
                    .when(badge.configured, |d| d.bg(color)),
            )
            .child(div().min_w_0().truncate().child(badge.label))
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(badge.hint.clone()).build(w, cx)
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|s, _, w, cx| s.open_model_picker(w, cx)))
    }

    fn open_model_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.agent.as_ref().is_some_and(|a| a.work.inline) {
            return;
        }
        if !self.ai_open() {
            self.toggle_ai(false, false, w, cx);
        }
        let Some(a) = self.agent.as_mut() else { return };
        if a.running.is_some() || a.change.is_some() || a.plan.is_some() {
            return;
        }
        if !a.setup {
            a.work.drawer = false;
            a.work.history_input = None;
            if ModelBadge::from_config(&a.config, a.connected).configured {
                a.menu = Some(ChatMenu::Models);
                if !a.catalog_loaded && a.config.openai_method() == CHATGPT {
                    a.refresh_catalog(cx);
                }
            } else {
                self.open_model_settings(w, cx);
            }
        } else {
            self.open_model_settings(w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{CHATGPT, Config, ModelBadge};
    #[test]
    fn distinguishes_missing_credentials_from_local_models() {
        let mut c = Config::default();
        assert_eq!(ModelBadge::from_config(&c, None).label, "AI 未配置");
        c.profiles[0].models.push("test".into());
        assert_eq!(ModelBadge::from_config(&c, None).label, "AI 缺密钥");
        c.profiles[0].key = true;
        assert_eq!(ModelBadge::from_config(&c, None).label, "AI · test");
        c.profiles[0].models.push("other".into());
        c.model = 1;
        assert_eq!(ModelBadge::from_config(&c, None).label, "AI · other");
        c.profiles[0].key = false;
        assert!(!ModelBadge::from_config(&c, None).configured);
        c.model = 0;
        c.provider = 5;
        c.profiles[5].models.push("local".into());
        assert!(ModelBadge::from_config(&c, None).configured);
        c.provider = CHATGPT;
        c.profiles[CHATGPT].models.push("自动".into());
        assert!(ModelBadge::from_config(&c, None).configured);
        assert_eq!(ModelBadge::from_config(&c, Some(false)).label, "AI 未登录");
        c.model = 9;
        assert!(!ModelBadge::from_config(&c, None).configured);
    }
}
