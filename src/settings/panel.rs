use super::*;

fn font_label(name: &str) -> &str {
    if name == ".SystemUIFont" {
        "系统字体"
    } else {
        name
    }
}
pub(super) fn section(s: &'static str) -> Div {
    div()
        .mt_3()
        .mb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink::muted())
        .child(crate::locale::tr(s))
}
pub(super) fn row() -> Div {
    div().flex().items_center().justify_between().gap_2().py_1()
}
impl Editor {
    pub(super) fn apply_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.settings;
        if s.names.is_empty() {
            s.values.clamp_metrics();
        } else {
            s.values.normalize(&s.names);
        }
        s.apply_theme(w, cx);
        s.error = s
            .file
            .as_ref()
            .and_then(|file| s.values.save(file).err())
            .map(|e| format!("设置未保存：{e}"));
        s.picker = None;
        w.focus(&s.focus);
        cx.notify();
    }
    pub(super) fn record_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.settings.recording else {
            return;
        };
        if k.key == "escape" {
            self.settings.recording = None;
            self.settings.key_notice = None;
        } else {
            let key = shortcuts::chord(k);
            match shortcuts::validate(&key, i, &self.settings.values) {
                Err(e) => self.settings.key_notice = Some(e),
                Ok(()) => {
                    let binding = &shortcuts::KEYS[i];
                    self.settings
                        .values
                        .shortcuts
                        .insert(binding.id.into(), key);
                    self.settings.recording = None;
                    self.settings.key_notice = None;
                    self.apply_settings(w, cx);
                }
            }
        }
        cx.notify();
    }
    fn shortcut_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let mut list = div()
            .id("shortcut-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (i, b) in shortcuts::KEYS.iter().enumerate() {
            let query = s.filter(cx);
            if !query.is_empty()
                && shortcuts::KEYS
                    .iter()
                    .any(|item| item.label.contains(&query))
                && !b.label.contains(&query)
            {
                continue;
            }
            if let Some(label) = match b.id {
                "h1" => Some("标题与正文"),
                "bold" => Some("行内格式"),
                "quote" => Some("引用与列表"),
                _ => None,
            } {
                list = list.child(section(label));
            }
            let active = s.recording == Some(i);
            let key = b.key(&s.values);
            list = list.child(
                s.highlight(b.label, cx)
                    .pr_2()
                    .child(crate::locale::tr(b.label))
                    .child(
                        div()
                            .id(("shortcut", i))
                            .min_w(px(108.))
                            .py_1()
                            .px_2()
                            .text_center()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if active {
                                ink::active()
                            } else {
                                ink::sidebar()
                            })
                            .text_color(if active || key != b.default {
                                ink::accent()
                            } else {
                                ink::text()
                            })
                            .hover(|d| d.bg(ink::hover()))
                            .child(if active {
                                "请按组合键…".to_string()
                            } else {
                                shortcuts::display(key)
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.settings.recording = (!active).then_some(i);
                                s.settings.key_notice = None;
                                w.focus(&s.settings.focus);
                                cx.notify();
                            })),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("点击右侧按键后录入新组合，Esc 取消。")),
            )
            .when_some(s.key_notice.clone().or_else(|| s.error.clone()), |d, e| {
                d.child(div().text_xs().text_color(ink::danger()).child(e))
            })
            .child(list)
            .child(
                row()
                    .child(
                        button("恢复默认快捷键").on_click(cx.listener(|s, _, w, cx| {
                            s.settings.values.shortcuts.clear();
                            s.settings.recording = None;
                            s.settings.key_notice = None;
                            s.apply_settings(w, cx);
                        })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ink::muted())
                            .child(crate::locale::tr("即时生效")),
                    ),
            )
    }
    fn font_list(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let q = s.query.read(cx).value().to_lowercase();
        let mut list = div()
            .id(("font-list", i))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll();
        let mut any = false;
        for (idx, name) in s.names.iter().enumerate() {
            if !font_label(name).to_lowercase().contains(q.trim()) {
                continue;
            }
            any = true;
            let selected = s.values.fonts[i] == *name;
            list = list.child(
                div()
                    .id(("font", idx))
                    .cursor_pointer()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .truncate()
                    .when(selected, |d| d.bg(ink::active()).text_color(ink::accent()))
                    .hover(|d| d.bg(ink::hover()))
                    .child(font_label(name).to_owned())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.fonts[i] = s.settings.names[idx].clone();
                        s.apply_settings(w, cx);
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .flex_1()
            .child(
                row()
                    .child(button("‹ 返回").on_click(cx.listener(|s, _, w, cx| {
                        s.settings.picker = None;
                        w.focus(&s.settings.focus);
                        cx.notify();
                    })))
                    .child(ROLES[i]),
            )
            .child(Input::new(&s.query))
            .child(list.when(!any, |d| {
                d.child(
                    div()
                        .p_3()
                        .text_color(ink::muted())
                        .child(crate::locale::tr("未找到匹配的字体")),
                )
            }))
    }

    pub(crate) fn preferences_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let v = &s.values;
        use super::window::Category::*;
        let pane = div().flex().flex_col().min_h_0().flex_1();
        if let Some(tool) = s.extras.tool {
            return pane.child(self.extra_panel(tool, cx));
        }
        if let Some(i) = s.picker {
            return pane.child(self.font_list(i, cx));
        }
        if s.category == Ai {
            return pane.child(self.model_preferences(cx));
        }
        if s.category == Keys {
            return pane.child(self.shortcut_panel(cx));
        }
        let mut modes = div().flex().p_1().gap_1().rounded_lg().bg(ink::sidebar());
        for (label, mode) in [
            ("跟随系统", Mode::System),
            ("浅色", Mode::Light),
            ("深色", Mode::Dark),
        ] {
            modes = modes.child(
                button(label)
                    .flex_1()
                    .text_center()
                    .when(v.mode == mode, |d| {
                        d.bg(ink::active()).font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.mode = mode;
                        if matches!(s.settings.values.paper, Paper::White | Paper::Night) {
                            s.settings.values.paper = Paper::Classic;
                        }
                        s.layout_cache.invalidate_from(0);
                        s.apply_settings(w, cx);
                    })),
            );
        }
        let mut papers = div().flex().gap_2();
        for (label, paper) in [
            ("纯白", Paper::White),
            ("暖纸", Paper::Ivory),
            ("护眼绿", Paper::Mist),
            ("深色", Paper::Night),
            ("经典", Paper::Classic),
        ] {
            let selected = v.paper == paper && ink::custom().is_none();
            papers = papers.child(
                div()
                    .id(label)
                    .flex_1()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(paper.color())
                    .border_1()
                    .border_color(if selected { ink::accent() } else { ink::line() })
                    .text_center()
                    .text_color(match paper {
                        Paper::White => rgb(0x23332f),
                        Paper::Night => rgb(0xe5eae7),
                        _ => ink::text(),
                    })
                    .hover(|d| d.border_color(ink::accent()))
                    .child(crate::locale::tr(label))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.paper = paper;
                        s.settings.values.custom_enabled = [false; 2];
                        match paper {
                            Paper::Night => s.settings.values.mode = Mode::Dark,
                            Paper::White | Paper::Ivory | Paper::Mist => {
                                s.settings.values.mode = Mode::Light
                            }
                            _ => {}
                        }
                        s.layout_cache.invalidate_from(0);
                        s.apply_settings(w, cx);
                    })),
            );
        }
        let mut body = div()
            .id(("preferences-body", s.category as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when(s.category == Buttons, |d| {
                d.child(self.title_preferences(cx))
                    .child(self.format_preferences(cx))
            })
            .when(s.category == Publishing, |d| {
                d.child(self.publishing_panel(cx))
            })
            .when(s.category == Writing, |d| {
                d.child(
                    s.highlight("沉浸模式", cx)
                        .child(crate::locale::tr("沉浸模式"))
                        .child(
                            button(if self.tools.writing.focus {
                                "退出沉浸"
                            } else {
                                "进入沉浸"
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.with_main(cx, |s, w, cx| s.immersive(w, cx))
                            })),
                        ),
                )
                .child(
                    s.highlight("打字机模式", cx)
                        .child(crate::locale::tr("打字机模式"))
                        .child(
                            button(if self.tools.writing.typewriter {
                                "已开启"
                            } else {
                                "已关闭"
                            })
                            .id("writer-mode")
                            .on_click(cx.listener(|s, _, _, cx| s.typewriter(cx))),
                        ),
                )
                .child(
                    s.highlight("选中文字显示工具栏", cx)
                        .child(crate::locale::tr("选中文字显示工具栏"))
                        .child(
                            button(if v.toolbar { "已开启" } else { "已关闭" })
                                .id("toggle-toolbar")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.settings.values.toolbar = !s.settings.values.toolbar;
                                    s.apply_settings(w, cx);
                                })),
                        ),
                )
                .child(section("写作体验"))
                .child(self.writing_options(cx))
            })
            .when(s.category == Maintenance, |d| {
                d.child(
                    row()
                        .child(section("新手引导"))
                        .child(button("查看引导").on_click(cx.listener(|s, _, w, cx| {
                            s.toggle_settings(w, cx);
                            s.settings.guide = Some(0);
                            cx.notify();
                        }))),
                )
                .child(section("工作区快照"))
                .child(crate::locale::tr(
                    "每个目录保留一份布局，不保存正文。恢复时保留其他标签。",
                ))
                .child(
                    row()
                        .child(button("保存快照").on_click(cx.listener(|s, _, _, cx| {
                            s.with_main(cx, |s, w, cx| s.checkpoint_action(false, w, cx))
                        })))
                        .child(button("恢复快照").on_click(cx.listener(|s, _, _, cx| {
                            s.with_main(cx, |s, w, cx| s.checkpoint_action(true, w, cx))
                        }))),
                )
                .child(self.tabs.checkpoint_notice.clone())
                .child(section("诊断中心"))
                .child(
                    row()
                        .child(button("生成本地摘要").on_click(cx.listener(|s, _, _, cx| {
                            s.settings.diagnostics =
                                Some(crate::app::diagnostics::summary(&s.timing));
                            cx.notify();
                        })))
                        .when(s.diagnostics.is_some(), |d| {
                            d.child(button("复制摘要").on_click(cx.listener(|s, _, _, cx| {
                                if let Some(data) = &s.settings.diagnostics {
                                    cx.write_to_clipboard(ClipboardItem::new_string(data.clone()));
                                }
                            })))
                        }),
                )
                .when_some(s.diagnostics.as_ref(), |d, data| {
                    d.child(div().text_xs().child(data.clone()))
                })
                .child(crate::locale::tr("仅在本机查看，不上传正文和路径"))
                .child(section("维护"))
                .child(
                    s.highlight("本地诊断日志 · 最多 10 份", cx)
                        .child(crate::locale::tr("本地诊断日志 · 最多 10 份"))
                        .child(button("打开目录").on_click(cx.listener(|s, _, _, cx| {
                            match crate::app::diagnostics::directory() {
                                Ok(path) => cx.open_with_system(&path),
                                Err(e) => {
                                    s.message = format!("打开诊断目录失败：{e}");
                                    cx.notify();
                                }
                            }
                        }))),
                )
                .child(row().child(crate::locale::tr("图片与公式缓存")).child(
                    button("清理缓存").on_click(cx.listener(|s, _, _, cx| {
                        s.clear_figures();
                        s.math_cache.clear();
                        s.formulas = Default::default();
                        s.message = "已清理缓存，当前可见内容将按需加载".into();
                        cx.notify();
                    })),
                ))
                .child(section("应用更新"))
                .child(
                    s.highlight("启动时检查更新", cx)
                        .child(crate::locale::tr("启动时检查更新"))
                        .child(
                            button(if v.updates { "已开启" } else { "已关闭" })
                                .id("toggle-updates")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.settings.values.updates = !s.settings.values.updates;
                                    s.apply_settings(w, cx);
                                })),
                        ),
                )
                .child(
                    s.highlight("自动下载稳定版", cx)
                        .child(crate::locale::tr("自动下载稳定版"))
                        .child(
                            button(if v.auto_download {
                                "已开启"
                            } else {
                                "已关闭"
                            })
                            .id("auto-download")
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.settings.values.auto_download = !s.settings.values.auto_download;
                                s.apply_settings(w, cx);
                            })),
                        ),
                )
                .child(self.update_panel(cx))
            })
            .when(s.category == Appearance, |d| {
                let mut languages = div().flex().gap_1();
                use crate::locale::Language;
                for (label, lang) in [
                    ("跟随系统", Language::System),
                    ("中文", Language::Chinese),
                    ("English", Language::English),
                ] {
                    languages = languages.child(
                        button(label)
                            .id(("language", lang as usize))
                            .when(v.language == lang, |d| d.bg(ink::active()))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.settings.values.language = lang;
                                lang.activate(cx);
                                s.apply_settings(w, cx);
                            })),
                    );
                }
                d.child(section("语言 / Language"))
                    .child(languages)
                    .child(section("外观"))
                    .child(modes)
                    .child(section("写作背景"))
                    .child(papers)
                    .child(self.background_settings(cx))
                    .child(
                        s.highlight("自定义背景与文字", cx)
                            .child(crate::locale::tr("自定义背景与文字"))
                            .child(button("编辑配色  ›").on_click(cx.listener(|s, _, w, cx| {
                                s.open_extra(super::extras::Tool::Theme, w, cx)
                            }))),
                    )
            })
            .when(s.category == Fonts, |d| {
                d.child(section("字体")).child(
                    div()
                        .rounded_lg()
                        .p_3()
                        .bg(v.page_color())
                        .text_size(px(v.size()))
                        .line_height(px(v.height(0)))
                        .child(v.text("墨页 · Moyink".into(), vec![], false, false))
                        .child(
                            div()
                                .text_sm()
                                .font_family(v.fonts[2].clone())
                                .text_color(ink::accent())
                                .child("let page = 1;"),
                        ),
                )
            });
        if s.category == Fonts {
            let q = s.filter(cx);
            let metric = !q.is_empty() && SCALES.iter().any(|(label, ..)| label.contains(&q));
            for (i, label) in ROLES.iter().enumerate() {
                if metric {
                    continue;
                }
                body = body.child(
                    s.highlight(label, cx)
                        .child(crate::locale::tr(label))
                        .child(
                            div()
                                .id(("role", i))
                                .rounded_md()
                                .hover(|d| d.bg(ink::hover()))
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .max_w(px(208.))
                                .truncate()
                                .text_color(ink::accent())
                                .child(format!("{}  ›", font_label(&v.fonts[i])))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.settings.picker = Some(i);
                                    s.settings.query.update(cx, |q, cx| {
                                        q.set_value("", w, cx);
                                        q.focus(w, cx);
                                    });
                                    cx.notify();
                                })),
                        ),
                );
            }
            body = body.child(section("排版"));
            for (i, (label, min, max, step)) in SCALES.iter().copied().enumerate() {
                if metric && !label.contains(&q) {
                    continue;
                }
                let value = v.metrics[i];
                let stepper = |symbol: &'static str, delta: i32, cx: &mut Context<Self>| {
                    button(symbol)
                        .bg(ink::sidebar())
                        .when(!(min..=max).contains(&(value + delta)), |d| d.opacity(0.4))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.settings.values.metrics[i] += delta;
                            s.apply_settings(w, cx);
                        }))
                };
                body = body.child(
                    s.highlight(label, cx)
                        .id(("setting", i))
                        .child(crate::locale::tr(label))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(stepper("−", -step, cx))
                                .child(div().w(px(78.)).text_center().child(if i == 1 {
                                    format!("{:.2} 倍", value as f32 / 100.)
                                } else {
                                    format!("{value} px")
                                }))
                                .child(stepper("+", step, cx)),
                        ),
                );
            }
        }
        pane.child(body.when(s.category == Maintenance, |d| {
            d.child(
                row()
                    .mt_3()
                    .border_t_1()
                    .border_color(ink::line())
                    .pt_3()
                    .child(button("恢复默认值").on_click(cx.listener(|s, _, w, cx| {
                        let disabled = std::mem::take(&mut s.settings.values.disabled);
                        s.settings.values = Values::default();
                        s.settings.values.disabled = disabled;
                        s.settings.values.language.activate(cx);
                        s.apply_settings(w, cx);
                    })))
                    .child(
                        div()
                            .text_xs()
                            .text_color(ink::muted())
                            .child(crate::locale::tr("更改即时生效")),
                    ),
            )
        }))
        .when_some(s.error.clone(), |d, e| {
            d.child(div().text_color(ink::danger()).child(e))
        })
    }
}
