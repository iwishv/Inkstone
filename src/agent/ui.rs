use super::*;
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
fn delta<'a>(old: &'a str, new: &'a str) -> (&'a str, &'a str) {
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
    (&old[..old.len() - tail], &new[..new.len() - tail])
}

impl Editor {
    fn ai_setup(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut choices = line();
        for i in [0, CHATGPT, 2, 3, 4, 5, 6, 1] {
            let name = SERVICES[i].0;
            choices = choices.child(pill(name, i == a.editing).on_click(cx.listener(
                move |s, _, w, cx| {
                    s.ai().configure(i, w, cx);
                    cx.notify();
                },
            )));
        }
        let mut fields = stack().w_full().child(choices);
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
                    .child(div().text_color(ink::muted()).child("使用 Nexus 时，请求和附带的文档内容会经该平台转发。")),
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
            } else if a.connected {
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
                } else {
                    "OpenAI 兼容 · Base URL"
                })
                .child(Input::new(&a.base))
                .child("模型 ID")
                .child(Input::new(&a.models))
                .child("API Key · macOS 钥匙串")
                .child(Input::new(&a.key))
                .child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child("仅使用可信地址。本机 Ollama 可留空。更换地址后需要重新填写密钥。"),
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
                            .child("按 DeepSeek 开放平台 API 账户余额计费"),
                    );
                }
                if a.fetching {
                    fields = fields.child("正在刷新…");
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
                            }
                            cx.notify();
                        })),
                    )
                    .when(!a.config.profile().models.is_empty(), |d| {
                        d.child(button("返回").on_click(cx.listener(|s, _, w, cx| {
                            let a = s.ai();
                            a.stop();
                            a.setup = false;
                            a.status.clear();
                            a.key.update(cx, |v, cx| v.set_value("", w, cx));
                            cx.notify();
                        })))
                    }),
            )
    }

    pub(crate) fn ai_panel(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let busy = a.running.is_some();
        let head = line()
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
                        pill("工具", a.work.drawer).on_click(cx.listener(|s, _, w, cx| {
                            let a = s.ai();
                            a.work.drawer = !a.work.drawer;
                            a.menu = None;
                            a.work.pending = None;
                            if a.work.query.is_none() {
                                a.work.query = Some(cx.new(|cx| {
                                    InputState::new(w, cx).placeholder("名称、搜索词或目标文件.md")
                                }));
                            }
                            cx.notify();
                        })),
                    )
                    .child(pill("新对话", false).on_click(cx.listener(|s, _, w, cx| {
                        s.ai().new_chat(w, cx);
                        cx.notify();
                    })))
                    .child(pill("配置", false).on_click(cx.listener(|s, _, w, cx| {
                        let i = s.ai().config.provider;
                        s.ai().menu = None;
                        s.ai().configure(i, w, cx);
                        cx.notify();
                    })))
                },
            )
            .child(
                pill("×", false)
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
            .w(px(338.))
            .h_full()
            .flex_shrink_0()
            .bg(ink::sidebar())
            .text_sm()
            .border_l_1()
            .border_color(ink::line())
            .p_3()
            .child(head)
            .child(body)
            .when(!a.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(a.status.clone()),
                )
            })
    }
    fn model_choices(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut models = stack().w_full().gap_1();
        if !a.history.is_empty() {
            models = models.child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child("切换服务商后，继续对话会附带最近 6 轮记录"),
            );
        }
        for i in std::iter::once(a.config.provider)
            .chain((0..SERVICES.len()).filter(|&i| i != a.config.provider))
        {
            let p = &a.config.profiles[i];
            if p.models.is_empty() {
                continue;
            }
            let mut heading = line().child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(SERVICES[i].0),
            );
            if i == CHATGPT {
                heading = heading.child(div().flex_1()).child(
                    pill(
                        if a.catalog.is_some() {
                            "加载中…"
                        } else {
                            "刷新模型"
                        },
                        false,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.ai().refresh_catalog(cx);
                        cx.notify();
                    })),
                );
            }
            models = models.child(heading.flex_shrink_0());
            for (j, m) in p.models.iter().enumerate() {
                let name = m.clone();
                let selected = i == a.config.provider && j == a.config.model;
                let label = format!("{}{m}", if selected { "✓ " } else { "" });
                #[cfg(feature = "layout-test")]
                let expected = label.len();
                let label = StyledText::new(label);
                #[cfg(feature = "layout-test")]
                let layout = label.layout().clone();
                models = models.child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .rounded_md()
                        .px_2()
                        .py_1()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .cursor_pointer()
                        .hover(|d| d.bg(ink::hover()))
                        .when(selected, |d| d.bg(ink::active()).text_color(ink::accent()))
                        .child(label)
                        .map(|row| {
                            #[cfg(feature = "layout-test")]
                            let row = row.on_children_prepainted(move |_, _, _| {
                                assert_eq!(layout.len(), expected, "model label truncated");
                            });
                            row
                        })
                        .id(("ai-model", i * 10000 + j))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let a = s.ai();
                            if a.running.is_some() || a.change.is_some() {
                                return;
                            }
                            if let Err(e) = a.select_model(i, &name) {
                                a.status = e;
                            } else {
                                a.prompt.update(cx, |v, cx| v.focus(w, cx));
                            }
                            cx.notify();
                        })),
                );
            }
        }
        models.child(
            div()
                .text_xs()
                .text_color(ink::muted())
                .w_full()
                .whitespace_normal()
                .child(a.config.profile().base.clone()),
        )
    }
    fn ai_chat(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let busy = a.running.is_some();
        let mut log = stack().w_full();
        if a.history.is_empty() && !busy && a.change.is_none() {
            log = log.child(
                div()
                    .pt_4()
                    .text_center()
                    .text_xs()
                    .text_color(ink::muted())
                    .child("⌘L 询问选区　⌘⇧I 改写选区"),
            );
            log = log.child(
                stack()
                    .items_center()
                    .pt_2()
                    .text_xs()
                    .text_color(ink::muted())
                    .child("通过 Nexus 接入多种 AI 模型")
                    .child(line().justify_center().child(nexus_link()).child(
                        pill("配置 Nexus", false).on_click(cx.listener(|s, _, w, cx| {
                            let a = s.ai();
                            a.menu = None;
                            a.configure(NEXUS, w, cx);
                            cx.notify();
                        })),
                    )),
            );
        }
        for (i, (q, r)) in a
            .history
            .iter()
            .enumerate()
            .skip(a.history.len().saturating_sub(40))
        {
            log = log.child(bubble("你", q)).child(bubble("助手", r));
            let mut links = line().justify_end().gap_3();
            if !busy && a.change.is_none() {
                links = links.child(
                    div()
                        .id(("retry", i))
                        .text_xs()
                        .text_color(ink::accent())
                        .cursor_pointer()
                        .child("编辑重试")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let a = s.ai();
                            if let Some((q, _)) = a.history.get(i) {
                                a.prompt.update(cx, |v, cx| {
                                    v.set_value(q.clone(), w, cx);
                                    v.focus(w, cx);
                                });
                            }
                            cx.notify();
                        })),
                );
            }
            log = log.child(
                links.child(
                    div()
                        .id(("ai-copy", i))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(ink::accent())
                        .child("复制")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some((_, r)) = s.ai().history.get(i) {
                                cx.write_to_clipboard(ClipboardItem::new_string(r.clone()));
                            }
                        })),
                ),
            );
        }
        if !busy
            && a.change.is_none()
            && let Some(proposal) = a.proposal()
        {
            use work::Proposal;
            let title = match proposal {
                Proposal::Read { .. } => "填入笔记引用",
                Proposal::Search { .. } => "填入搜索词",
                Proposal::Write { .. } => "预览文件修改",
            };
            log = log.child(button(title).bg(ink::active()).on_click(cx.listener(
                |s, _, w, cx| {
                    let Some(op) = s.ai().proposal() else {
                        return;
                    };
                    match op {
                        Proposal::Read { name } => {
                            if name.contains(['{', '}', '\n', '\r']) {
                                return;
                            }
                            s.ai()
                                .prompt
                                .update(cx, |v, cx| v.set_value(format!("@{{{name}}} "), w, cx));
                        }
                        Proposal::Search { name } => {
                            let a = s.ai();
                            a.work.drawer = true;
                            a.work.query =
                                Some(cx.new(|cx| InputState::new(w, cx).default_value(name)));
                        }
                        Proposal::Write { name, content } => match s.preview_write(&name) {
                            Ok(mut p) => {
                                p.new = content;
                                let a = s.ai();
                                a.work.pending = Some(p);
                                a.work.drawer = true;
                                a.work.query =
                                    Some(cx.new(|cx| InputState::new(w, cx).default_value(name)));
                            }
                            Err(e) => s.ai().status = e,
                        },
                    }
                    cx.notify();
                },
            )));
        }
        if let Some(r) = &a.running {
            log = log.child(bubble("你", &r.question)).child(bubble(
                "生成中…",
                if r.sources.is_some() {
                    "正在准备文件修改预览"
                } else {
                    &r.reply
                },
            ));
        }
        if let Some(plan) = &a.plan {
            for f in &plan.files {
                let (before, after) = delta(f.old.as_deref().unwrap_or(""), &f.new);
                log = log.child(format!(
                    "{} · {}",
                    if f.old.is_some() { "修改" } else { "新建" },
                    f.name
                ));
                if !before.is_empty() {
                    log = log.child(bubble("− 原文", before).text_color(ink::danger()));
                }
                if !after.is_empty() {
                    log = log.child(bubble("+ 新内容", after).text_color(ink::accent()));
                }
            }
        }

        if let Some(c) = &a.change {
            let old = &c.target.text[c.target.range.clone()];
            let (before, after) = delta(old, &c.reply);
            log = log
                .child(bubble("− 原文变化部分", before).text_color(ink::danger()))
                .child(bubble("+ 建议变化部分", after).text_color(ink::accent()))
                .child(bubble("替换后的完整内容", &c.reply));
        }
        let panel = stack().w_full().min_h_0().flex_1().child(
            div()
                .id("ai-chat")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&a.scroll)
                .child(log),
        );
        if busy {
            return panel.child(button("停止生成").text_color(ink::danger()).on_click(
                cx.listener(|s, _, _, cx| {
                    s.ai().stop();
                    cx.notify();
                }),
            ));
        }
        if let Some(plan) = &a.plan {
            return panel
                .child(format!("共 {} 个文件 · 确认后保存到磁盘", plan.files.len()))
                .child(
                    line()
                        .child(
                            pill("确认全部写入", true)
                                .on_click(cx.listener(|s, _, w, cx| s.apply_batch(false, w, cx))),
                        )
                        .child(pill("取消", false).on_click(cx.listener(|s, _, _, cx| {
                            s.ai().plan = None;
                            s.ai().status = "已取消，未修改文件".into();
                            cx.notify();
                        }))),
                );
        }
        if a.work.inline && a.change.is_none() {
            return panel.child("请在正文浮窗输入修改要求");
        }
        if a.change.is_some() {
            return panel.child(
                line()
                    .child(
                        pill("采用全部建议", true).on_click(cx.listener(|s, _, w, cx| {
                            s.accept_ai(w, cx);
                            cx.notify();
                        })),
                    )
                    .child(pill("拒绝", false).on_click(cx.listener(|s, _, _, cx| {
                        let a = s.ai();
                        a.change = None;
                        a.work.inline = false;
                        a.status.clear();
                        cx.notify();
                    }))),
            );
        }
        let panel = panel.when(
            a.undo_batch
                .as_ref()
                .is_some_and(|b| self.tree.as_ref().is_some_and(|t| t.root == b.root)),
            |p| {
                p.child(
                    pill("撤销上次 Agent 写入", false)
                        .on_click(cx.listener(|s, _, w, cx| s.apply_batch(true, w, cx))),
                )
            },
        );
        let scope = match a.scope {
            Scope::Agent
                if self.path.as_ref().is_some_and(|p| {
                    self.tree.as_ref().is_some_and(|t| p.starts_with(&t.root))
                }) =>
            {
                "当前标签"
            }
            Scope::Agent => "当前目录",
            Scope::Folder if self.tree.is_some() => "当前目录",
            Scope::Folder => "未开目录",
            Scope::None => "不附文档",
            Scope::Selection => "选区",
            Scope::Document => "全文",
        };
        let model = a
            .config
            .profile()
            .models
            .get(a.config.model)
            .map(String::as_str)
            .unwrap_or("选择模型");
        let toggle = |menu: ChatMenu, label: String| {
            let open = a.menu == Some(menu);
            div()
                .id(if menu == ChatMenu::Models {
                    "chat-model"
                } else {
                    "chat-options"
                })
                .cursor_pointer()
                .text_xs()
                .px_1()
                .py_1()
                .rounded_md()
                .text_color(ink::accent())
                .hover(|d| d.bg(ink::hover()))
                .when(open, |d| d.bg(ink::active()))
                .flex()
                .items_center()
                .gap_1()
                .when(menu == ChatMenu::Models, |d| d.flex_1().min_w_0())
                .when(menu == ChatMenu::Options, |d| d.flex_shrink_0())
                .child(div().min_w_0().truncate().child(label))
                .child(if open { "▴" } else { "▾" })
                .on_click(cx.listener(move |s, _, _, cx| {
                    let a = s.ai();
                    a.menu = (!open).then_some(menu);
                    if a.menu == Some(ChatMenu::Models) && !a.catalog_loaded {
                        a.refresh_catalog(cx);
                    }
                    cx.notify();
                }))
        };
        let model_button = toggle(
            ChatMenu::Models,
            format!("{} · {model}", SERVICES[a.config.provider].0),
        );
        let options_button = toggle(
            ChatMenu::Options,
            format!(
                "{} · {scope}",
                if a.scope == Scope::Agent {
                    "Agent"
                } else if a.edit {
                    "改写"
                } else {
                    "对话"
                }
            ),
        );
        let panel = panel.when_some(a.menu, |panel, menu| {
            let content = match menu {
                ChatMenu::Models => self.model_choices(cx),
                ChatMenu::Options => self.chat_options(cx),
            };
            panel.child(
                div()
                    .id("chat-menu")
                    .w_full()
                    .min_w_0()
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .bg(ink::paper())
                    .rounded_md()
                    .p_2()
                    .child(content),
            )
        });
        #[cfg(feature = "layout-test")]
        let panel = panel.on_children_prepainted(|items, _, _| {
            if std::env::var_os("INKSTONE_AGENT_TEST").is_some()
                && items[items.len() - 2].size.height < px(70.)
            {
                eprintln!("prompt collapsed: {:?}", items[items.len() - 2].size);
                std::process::exit(4);
            }
        });
        let footer = line()
            .flex_nowrap()
            .flex_shrink_0()
            .child(model_button)
            .child(options_button)
            .child(
                button("发送")
                    .bg(ink::accent())
                    .text_color(ink::paper())
                    .on_click(cx.listener(|s, _, w, cx| s.submit_prompt(w, cx))),
            );
        #[cfg(feature = "layout-test")]
        let footer = footer.on_children_prepainted(|items, _, _| {
            assert!(items[0].size.width > px(36.));
            assert!(items[2].right() - items[0].left() <= px(314.));
        });
        panel.child(Self::prompt_box(a, px(100.), cx)).child(footer)
    }
    fn chat_options(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut scopes = line();
        for (label, scope) in [
            ("当前目录", Scope::Folder),
            ("不附文档", Scope::None),
            ("选区", Scope::Selection),
            ("全文", Scope::Document),
        ] {
            scopes = scopes.child(pill(label, a.scope == scope).on_click(cx.listener(
                move |s, _, _, cx| {
                    let a = s.ai();
                    a.scope = scope;
                    if matches!(scope, Scope::Folder | Scope::None) {
                        a.edit = false;
                    }
                    a.status.clear();
                    cx.notify();
                },
            )));
        }
        stack()
            .child(
                line()
                    .child(pill("Agent", a.scope == Scope::Agent).on_click(cx.listener(
                        |s, _, _, cx| {
                            let a = s.ai();
                            a.scope = Scope::Agent;
                            a.edit = false;
                            a.menu = None;
                            a.status = "描述修改需求，预览后确认写入".into();
                            cx.notify();
                        },
                    )))
                    .child(
                        pill("对话", !a.edit && a.scope != Scope::Agent).on_click(cx.listener(
                            |s, _, _, cx| {
                                if s.ai().scope == Scope::Agent {
                                    s.ai().scope = Scope::Folder;
                                }
                                s.ai().edit = false;
                                cx.notify();
                            },
                        )),
                    )
                    .child(pill("改写", a.edit).on_click(cx.listener(|s, _, _, cx| {
                        let a = s.ai();
                        a.edit = true;
                        if matches!(a.scope, Scope::Folder | Scope::None | Scope::Agent) {
                            a.scope = Scope::Selection;
                        }
                        cx.notify();
                    }))),
            )
            .when(a.scope != Scope::Agent, |d| d.child(scopes))
            .child(div().text_xs().text_color(ink::muted()).child(if a.edit {
                "仅发送本次要求和指定原文，确认后写入"
            } else if a.scope == Scope::Agent {
                "默认修改当前标签，点名其他文件可切换目标"
            } else if a.scope == Scope::Folder {
                "提问时发送文件名和笔记正文，超限时选取片段"
            } else {
                "附带最近 6 轮对话 · @文件名.md 引用笔记"
            }))
    }
}
#[cfg(test)]
mod tests {
    use super::delta;
    #[test]
    fn unicode_diff() {
        assert_eq!(delta("墨页🍎好", "墨页🌿好"), ("🍎", "🌿"));
        assert_eq!(delta("书", "新书"), ("", "新"));
    }
}
