use super::*;

impl Editor {
    fn source_cards(&self, a: &Agent, cx: &mut Context<Self>) -> Div {
        let mut log = stack();
        log = log.child(
            div()
                .text_xs()
                .child(crate::locale::tr("本次检索原文 · 点击核对发送时的片段")),
        );
        for (j, (label, excerpt)) in a.evidence.iter().enumerate() {
            log = log.child(
                div()
                    .id(("source", j))
                    .cursor_pointer()
                    .text_color(ink::accent())
                    .child(format!("[{label}]"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let a = s.ai();
                        a.expanded = (a.expanded != Some(j)).then_some(j);
                        cx.notify();
                    })),
            );
            if a.expanded == Some(j) {
                log = log.child(bubble("原文", excerpt));
            }
        }
        log
    }
    fn review_cards(
        &self,
        file: Option<usize>,
        pieces: &[diff::Piece],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut list = stack().flex_shrink_0();
        for (i, p) in pieces.iter().enumerate().filter(|(_, p)| p.changed()) {
            let old = p.old.as_deref().unwrap_or("");
            let new = p.new.as_deref().unwrap_or("");
            let (left, right) = changed_ranges(old, new);
            let mut row = line().child(div().text_xs().child(format!("差异行 {}", i + 1)));
            for (label, keep) in [("接受", false), ("拒绝", true)] {
                row = row.child(
                    pill(label, p.keep == keep)
                        .id((label, i))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let a = s.ai();
                            let parts = match file {
                                Some(n) => a.reviews.get_mut(n),
                                None => Some(&mut a.work.pieces),
                            };
                            if let Some(piece) = parts.and_then(|v| v.get_mut(i)) {
                                piece.keep = keep;
                            }
                            cx.notify();
                        })),
                );
            }
            list = list.child(
                stack()
                    .id(("review-card", i))
                    .p_2()
                    .rounded_md()
                    .bg(ink::paper())
                    .child(row)
                    .when(p.old.is_some(), |d| {
                        d.child(
                            div()
                                .text_color(ink::danger())
                                .child(review::marked_line(old, left, false)),
                        )
                    })
                    .when(p.new.is_some(), |d| {
                        d.child(
                            div()
                                .text_color(ink::accent())
                                .child(review::marked_line(new, right, true)),
                        )
                    }),
            );
        }
        list.id(("review-file", file.unwrap_or(9999)))
    }
    fn model_choices(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut models = stack().w_full().gap_1();
        if !a.history.is_empty() {
            models = models.child(div().text_xs().text_color(ink::muted()).child(
                crate::locale::tr("切换服务商后，继续对话会附带最近 6 轮记录"),
            ));
        }
        for i in std::iter::once(a.config.provider)
            .chain((0..SERVICES.len()).filter(|&i| i != a.config.provider))
        {
            let p = &a.config.profiles[i];
            if matches!(i, OPENAI_API | CHATGPT) && i != a.config.openai_method() {
                continue;
            }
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
    pub(super) fn ai_chat(&self, cx: &mut Context<Self>) -> Div {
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
                    .child(platform::hint("⌘L 询问选区　⌘K 行内改写"))
                    .child(crate::locale::tr(
                        "引用：@笔记.md、@{选区}、@{#标题}、@{资料/}",
                    )),
            );
            log = log.child(
                stack()
                    .items_center()
                    .pt_2()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("通过 Nexus 接入多种 AI 模型"))
                    .child(line().justify_center().child(nexus_link()).child(
                        pill("配置 Nexus", false).on_click(cx.listener(|s, _, w, cx| {
                            let a = s.ai();
                            a.menu = None;
                            if a.can_configure() && !a.configuring {
                                a.configure(NEXUS, w, cx);
                            }
                            s.open_model_settings(w, cx);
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
            if i + 1 == a.history.len() && !a.evidence.is_empty() {
                log = log.child(self.source_cards(a, cx));
            }
            let mut links = line().justify_end().gap_3();
            if !busy && a.change.is_none() {
                if a.plan.is_none() && a.work.can_branch(i) {
                    links = links.child(
                        div()
                            .id(("fork", i))
                            .text_xs()
                            .text_color(ink::accent())
                            .cursor_pointer()
                            .child(crate::locale::tr("从此分支"))
                            .on_click(cx.listener(move |s, _, w, cx| s.fork_chat(i, w, cx))),
                    );
                }
                links = links.child(
                    div()
                        .id(("retry", i))
                        .text_xs()
                        .text_color(ink::accent())
                        .cursor_pointer()
                        .child(crate::locale::tr("编辑重试"))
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
                        .child(crate::locale::tr("复制"))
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
            && a.plan.is_none()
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
                            a.work.history_input = None;
                            a.work.drawer = true;
                            a.work.query =
                                Some(cx.new(|cx| InputState::new(w, cx).default_value(name)));
                        }
                        Proposal::Write { name, content } => match s.preview_write(&name) {
                            Ok(mut p) => {
                                p.new = content;
                                s.ai().review_write(p);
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
            log = stack().w_full();
            if !a.evidence.is_empty() {
                log = log.child(self.source_cards(a, cx));
            }
            for (i, f) in plan.files.iter().enumerate() {
                if i != a.review_file {
                    continue;
                }
                if plan.files.len() > 1 {
                    let checked = a.selected.contains(&f.name);
                    let name = f.name.clone();
                    log = log.child(
                        pill(
                            if checked {
                                "☑ 已选择"
                            } else {
                                "☐ 选择写入"
                            },
                            checked,
                        )
                        .id(("file-choice", i))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let set = &mut s.ai().selected;
                            if !set.remove(&name) {
                                set.insert(name.clone());
                            }
                            cx.notify();
                        })),
                    );
                }
                log = log.child(format!(
                    "{} · {}",
                    if f.old.is_some() { "修改" } else { "新建" },
                    f.name
                ));
                if let Some(pieces) = a.reviews.get(i) {
                    log = log.child(self.review_cards(Some(i), pieces, cx));
                }
            }
        }
        if a.change.is_some() {
            log = log.child(self.review_cards(None, &a.work.pieces, cx));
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
            if a.scope == Scope::Agent
                && let Some(r) = &a.running
            {
                let paused = a.tasks.paused();
                return panel
                    .child(div().text_xs().child(format!(
                        "任务中心 · #{} · {}",
                        r.id,
                        if paused {
                            "已暂停处理，远端仍可能计费"
                        } else if a.status.is_empty() {
                            "执行中"
                        } else {
                            &a.status
                        }
                    )))
                    .child(
                        line()
                            .child(
                                button(if paused {
                                    "继续任务"
                                } else {
                                    "暂停任务"
                                })
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.ai().tasks.toggle();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(button("取消任务").text_color(ink::danger()).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.ai().stop();
                                    cx.notify();
                                }),
                            )),
                    );
            }
            return panel.child(button("停止生成").text_color(ink::danger()).on_click(
                cx.listener(|s, _, _, cx| {
                    s.ai().stop();
                    cx.notify();
                }),
            ));
        }
        if let Some(plan) = &a.plan {
            return panel
                .child(if plan.files.len() == 1 {
                    "确认后写入此文件".into()
                } else {
                    format!(
                        "已选 {}/{} · 未选文件不写入",
                        a.selected.len(),
                        plan.files.len()
                    )
                })
                .when(plan.files.len() > 1, |d| {
                    let count = plan.files.len();
                    let mut nav = line();
                    for (title, index) in [
                        ("上一个", (a.review_file + count - 1) % count),
                        ("下一个", (a.review_file + 1) % count),
                    ] {
                        nav = nav.child(pill(title, false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.ai().review_file = index;
                                s.ai().scroll.set_offset(point(px(0.), px(0.)));
                                cx.notify();
                            },
                        )));
                    }
                    d.child(nav.child(format!("第 {} / {} 个文件", a.review_file + 1, count)))
                        .when(!a.selected.is_empty(), |d| {
                            d.child(pill("清空选择", false).on_click(cx.listener(|s, _, _, cx| {
                                s.ai().selected.clear();
                                cx.notify();
                            })))
                        })
                })
                .child(
                    line()
                        .child(
                            pill(
                                if plan.files.len() == 1 {
                                    "确认写入"
                                } else {
                                    "写入所选"
                                },
                                true,
                            )
                            .on_click(cx.listener(|s, _, w, cx| s.apply_batch(false, w, cx))),
                        )
                        .child(pill("取消", false).on_click(cx.listener(|s, _, _, cx| {
                            s.ai().review_plan(None);
                            s.ai().status = "已取消，未修改文件".into();
                            cx.notify();
                        }))),
                );
        }
        if a.work.inline && a.change.is_none() {
            return panel.child(crate::locale::tr("请在正文浮窗输入修改要求"));
        }
        if a.change.is_some() {
            return panel.child(
                line()
                    .child(
                        pill("应用所选行", true).on_click(cx.listener(|s, _, w, cx| {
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
        let panel = panel.when(!a.journal.actions.is_empty(), |p| {
            p.child(
                pill("操作历史", a.journal.open).on_click(cx.listener(|s, _, _, cx| {
                    let log = &mut s.ai().journal;
                    log.open = !log.open;
                    cx.notify();
                })),
            )
            .when(a.journal.open, |p| {
                let mut list = div()
                    .id("ai-journal")
                    .max_h(px(155.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_xs()
                            .child(crate::locale::tr("本次运行 · 最近操作优先")),
                    );
                for (i, entry) in a.journal.actions.iter().enumerate().rev() {
                    list =
                        list.child(
                            line()
                                .child(div().min_w_0().flex_1().text_xs().child(entry.label()))
                                .child(pill("回滚", false).id(("rollback", i)).on_click(
                                    cx.listener(move |s, _, w, cx| s.rollback_ai(i, w, cx)),
                                )),
                        );
                }
                p.child(list)
            })
        });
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
            Scope::Knowledge => "知识库",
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
                    if a.menu == Some(ChatMenu::Models)
                        && !a.catalog_loaded
                        && a.config.openai_method() == CHATGPT
                    {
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
                    let opts = a.work.project.at(self.tree.as_ref().map(|t| &t.root));
                    if opts.task {
                        "任务"
                    } else if opts.cite || opts.rules {
                        "Agent+"
                    } else {
                        "Agent"
                    }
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
            if std::env::var_os("MOYINK_AGENT_TEST").is_some()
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
        let owner = cx.entity();
        #[cfg(feature = "layout-test")]
        let footer = footer.on_children_prepainted(move |items, w, cx| {
            assert!(items[0].size.width > px(36.));
            assert!(
                items[2].right() - items[0].left() <= px(owner.read(cx).geometry(w).right - 24.)
            );
        });
        panel
            .on_drop(cx.listener(Self::drop_chat))
            .drag_over::<ExternalPaths>(|d, _, _, _| d.bg(ink::active()))
            .when(!a.attachments.is_empty(), |d| {
                let mut list = div().id("chat-files").max_h(px(84.)).overflow_y_scroll();
                for (i, file) in a.attachments.iter().enumerate() {
                    list = list.child(
                        line()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .child(file.name.clone()),
                            )
                            .child(pill("移除", false).id(("remove-attachment", i)).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    let a = s.ai();
                                    if i < a.attachments.len() {
                                        a.attachments.remove(i);
                                    }
                                    a.status.clear();
                                    cx.notify();
                                }),
                            )),
                    );
                }
                d.child(list)
            })
            .child(Self::prompt_box(a, px(100.), cx))
            .child(footer)
    }
    fn chat_options(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut scopes = line();
        for (label, scope) in [
            ("知识库", Scope::Knowledge),
            ("当前目录", Scope::Folder),
            ("不附文档", Scope::None),
            ("选区", Scope::Selection),
            ("全文", Scope::Document),
        ] {
            scopes = scopes.child(pill(label, a.scope == scope).on_click(cx.listener(
                move |s, _, _, cx| {
                    let a = s.ai();
                    a.scope = scope;
                    if matches!(scope, Scope::Knowledge | Scope::Folder | Scope::None) {
                        a.edit = false;
                    }
                    a.status.clear();
                    cx.notify();
                },
            )));
        }
        stack()
            .child(
                button("剪贴板图片转 LaTeX").on_click(cx.listener(|s, _, w, cx| {
                    s.ai().menu = None;
                    s.clipboard_math(w, cx);
                })),
            )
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
                        if matches!(
                            a.scope,
                            Scope::Knowledge | Scope::Folder | Scope::None | Scope::Agent
                        ) {
                            a.scope = Scope::Selection;
                        }
                        cx.notify();
                    }))),
            )
            .when(a.scope != Scope::Agent, |d| d.child(scopes))
            .when(a.scope==Scope::Agent,|d|{
                let prefs=a.work.project.at(self.tree.as_ref().map(|t|&t.root));
                let mut options=line().flex_wrap();
                for (label,active) in [("多步骤任务",prefs.task),("智能引用",prefs.cite),("项目规则",prefs.rules)]{
                    options=options.child(pill(label,active).on_click(cx.listener(move|s,_,_,cx|{
                        if let Some(root)=s.tree.as_ref().map(|t|t.root.clone()){
                            let p=s.ai().work.project.select(root);
                            let flag=match label{"项目规则"=>&mut p.rules,"智能引用"=>&mut p.cite,_=>&mut p.task};
                            *flag=!*flag;
                            s.ai().status.clear();
                        }else{s.ai().status="请先打开笔记目录".into();}
                        cx.notify();
                    })));
                }
                d.child(options).child(div().text_xs().text_color(ink::muted()).child(crate::locale::tr("仅本目录 · 多步骤至少调用 3 次；引用最多附 6 段；仅为可信目录开启规则，会发送根目录 MOYINK.md（≤8 KiB）。")))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("手动引用 · @笔记.md　@{资料/}　@{选区}　@{#章节名}")),
            )
            .when(a.scope == Scope::Knowledge, |d| {
                d.child(
                    pill("清除本地索引", false).on_click(cx.listener(|s, _, _, cx| {
                        s.ai().knowledge = Default::default();
                        s.ai().status = "索引已清除，下次提问时重建".into();
                        cx.notify();
                    })),
                )
            })
            .child(div().text_xs().text_color(ink::muted()).child(if a.edit {
                "仅发送本次要求和指定原文，确认后写入"
            } else if a.scope == Scope::Agent {
                "默认修改当前标签，点名其他文件可切换目标"
            } else if a.scope == Scope::Knowledge {
                "本地关键词与语义检索 · 最多附 6 段及相对路径，另附对话历史"
            } else if a.scope == Scope::Folder {
                "提问时发送文件名和笔记正文，超限时选取片段"
            } else {
                "附带最近 6 轮对话 · @文件名.md 引用笔记"
            }))
    }
}
