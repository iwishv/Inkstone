use super::*;

impl Editor {
    pub(super) fn ai_setup(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut choices = line();
        let openai = matches!(a.editing, OPENAI_API | CHATGPT);
        for i in [NEXUS, OPENAI_API, 2, 3, 4, 5, 6] {
            let (name, active, target) = if i == OPENAI_API {
                ("OpenAI", openai, a.config.openai_method())
            } else {
                (SERVICES[i].0, i == a.editing, i)
            };
            choices =
                choices.child(pill(name, active).on_click(cx.listener(move |s, _, w, cx| {
                    if !active {
                        s.ai().configure(target, w, cx);
                        cx.notify();
                    }
                })));
        }
        let mut fields = stack().w_full().child(choices);
        if openai && cfg!(any(target_os = "linux", target_os = "macos")) {
            let mut methods = line().child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("连接方式")),
            );
            for (i, label) in [(CHATGPT, "浏览器授权"), (OPENAI_API, "API Key")] {
                methods = methods.child(pill(label, a.editing == i).on_click(cx.listener(
                    move |s, _, w, cx| {
                        if s.ai().editing != i {
                            s.ai().configure(i, w, cx);
                            cx.notify();
                        }
                    },
                )));
            }
            fields = fields.child(methods.flex_shrink_0());
        }
        if a.editing == NEXUS {
            let original =
                a.base.read(cx).value().trim().trim_end_matches('/') == SERVICES[NEXUS].1;
            fields = fields.child(
                stack()
                    .p_2()
                    .rounded_md()
                    .bg(ink::paper())
                    .text_xs()
                    .child(line().child(nexus_link()).child("nexusapi.dpdns.org"))
                    .child(if original {
                        "登录 Nexus，在模型广场查看模型 ID，在控制台创建 API Key。填入下方后点击「保存并使用」。"
                    } else {
                        "当前不是 Nexus 默认地址，请勿在此填入 Nexus 密钥。"
                    })
                    .child(div().text_color(ink::muted()).child(crate::locale::tr("使用 Nexus 时，请求和附带的文档内容会经该平台转发。"))),
            );
        }
        if a.editing == CHATGPT {
            fields = fields.child(bubble(
                "OpenAI · ChatGPT",
                "浏览器授权后使用账户的 Codex 额度。保存后在输入框下方选择模型。",
            ));
            if a.auth.is_some() {
                fields = fields.child(button("取消授权").on_click(cx.listener(|s, _, _, cx| {
                    let a = s.ai();
                    a.stop();
                    a.status = "已取消".into();
                    cx.notify();
                })));
            } else if a.connected == Some(true) {
                fields = fields.child(button("退出墨页中的 ChatGPT").on_click(cx.listener(
                    |s, _, _, cx| {
                        s.ai().authorize(codex::Action::Logout, cx);
                        cx.notify();
                    },
                )));
            } else {
                fields = fields.child(button("用 ChatGPT 登录").bg(ink::active()).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.ai().authorize(codex::Action::Login, cx);
                        cx.notify();
                    }),
                ));
            }
        } else {
            fields = fields
                .child(if a.editing == 2 {
                    "Claude Messages · Base URL"
                } else if a.editing == OPENAI_API {
                    "OpenAI API · Base URL"
                } else {
                    "OpenAI 兼容 · Base URL"
                })
                .child(Input::new(&a.base))
                .child(crate::locale::tr("模型 ID"))
                .child(Input::new(&a.models))
                .child(if cfg!(target_os = "macos") {
                    "API Key · macOS 钥匙串"
                } else if cfg!(windows) {
                    "API Key · Windows 凭据管理器"
                } else {
                    "API Key · Secret Service"
                })
                .child(Input::new(&a.key))
                .child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(crate::locale::tr(
                            "仅使用可信地址。本机 Ollama 可留空。更换地址后需要重新填写密钥。",
                        )),
                );
            if (1..=4).contains(&a.editing) {
                let site = match a.editing {
                    1 => "https://platform.openai.com/api-keys",
                    2 => "https://platform.claude.com/settings/keys",
                    3 => "https://aistudio.google.com/apikey",
                    _ => "https://platform.deepseek.com/api_keys",
                };
                fields = fields.child(
                    pill("登录官方平台获取 Key", false).on_click(move |_, _, cx| cx.open_url(site)),
                );
                if a.editing == 4 {
                    fields = fields.child(
                        div()
                            .text_xs()
                            .child(crate::locale::tr("按 DeepSeek 开放平台 API 账户余额计费")),
                    );
                }
                if a.fetching {
                    fields = fields.child(crate::locale::tr("正在刷新…"));
                } else {
                    fields = fields.child(
                        pill(
                            if a.editing == 4 {
                                "刷新模型与余额"
                            } else {
                                "刷新官方模型"
                            },
                            true,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.ai().discover(cx);
                            cx.notify();
                        })),
                    );
                }
                if !a.balance.is_empty() {
                    fields = fields.child(format!("账户余额 · {}", a.balance));
                }
                if !a.offers.is_empty() {
                    let mut list = stack();
                    let value = a.models.read(cx).value();
                    for (n, id) in a.offers.iter().enumerate() {
                        let selected = value.split([',', '，']).any(|s| s.trim() == id);
                        let id = id.clone();
                        list = list.child(
                            div()
                                .id(("official-model", n))
                                .rounded_md()
                                .px_2()
                                .py_1()
                                .cursor_pointer()
                                .text_xs()
                                .hover(|d| d.bg(ink::hover()))
                                .when(selected, |d| d.bg(ink::active()))
                                .child(format!("{} {id}", if selected { "✓" } else { "+" }))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.ai().models.update(cx, |v, cx| {
                                        let mut names: Vec<_> = v
                                            .value()
                                            .split([',', '，'])
                                            .map(str::trim)
                                            .filter(|t| !t.is_empty() && *t != id)
                                            .map(String::from)
                                            .collect();
                                        if !selected {
                                            names.push(id.clone());
                                        }
                                        v.set_value(names.join(", "), w, cx);
                                    });
                                    cx.notify();
                                })),
                        );
                    }
                    fields = fields.child(list);
                }
            }
            if a.config.profiles[a.editing].key {
                fields = fields.child(button("移除已保存密钥").text_color(ink::danger()).on_click(
                    cx.listener(|s, _, _, cx| {
                        let a = s.ai();
                        let p = &mut a.config.profiles[a.editing];
                        let result = transport::endpoint(&p.base, a.editing == 2)
                            .and_then(|url| transport::store_key(url.as_str(), ""));
                        a.status = match result {
                            Ok(()) => {
                                p.key = false;
                                a.config.save().err().unwrap_or("密钥已移除".into())
                            }
                            Err(e) => e,
                        };
                        cx.notify();
                    }),
                ));
            }
        }
        stack()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("ai-settings")
                    .w_full()
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .child(fields),
            )
            .child(
                line()
                    .child(
                        pill("保存并使用", true).on_click(cx.listener(|s, _, w, cx| {
                            if let Err(e) = s.ai().save_profile(w, cx) {
                                s.ai().status = e;
                            } else {
                                s.ai().status = "已保存并使用当前模型".into();
                            }
                            cx.notify();
                        })),
                    )
                    .when(!a.config.profile().models.is_empty(), |d| {
                        d.child(button("返回").on_click(cx.listener(|s, _, w, cx| {
                            let a = s.ai();
                            a.stop();
                            a.configuring = false;
                            a.status.clear();
                            a.key.update(cx, |v, cx| v.set_value("", w, cx));
                            cx.notify();
                        })))
                    }),
            )
    }
}
