use super::*;
use extras::Tool;
use panel::{row, section};

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Category {
    #[default]
    Appearance,
    Fonts,
    Writing,
    Publishing,
    Keys,
    Ai,
    Buttons,
    Maintenance,
}
use Category::*;
impl Category {
    pub(super) fn label(self) -> &'static str {
        match self {
            Appearance => "外观与背景",
            Fonts => "字体与排版",
            Writing => "写作体验",
            Publishing => "出版与导出",
            Keys => "快捷键",
            Ai => "AI 与模型",
            Buttons => "自定义工具栏",
            Maintenance => "更新与维护",
        }
    }
}

struct SettingsWindow(WeakEntity<Editor>);
impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |s, cx| s.settings_view(cx))
            .unwrap_or_else(|_| div())
    }
}

impl Editor {
    pub(crate) fn open_model_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.toggle_settings(w, cx);
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            if let Some(handle) = owner.upgrade().and_then(|o| o.read(cx).settings.window) {
                let _ = handle.update(cx, |_, win, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.settings.category != Ai {
                            s.select_settings(Ai, None, win, cx);
                        }
                    });
                });
            }
        });
    }
    pub(super) fn with_main(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
    ) {
        let main = self.settings.main;
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| action(s, w, cx));
            });
        });
    }
    fn leave_category(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.category == Publishing {
            self.save_page_text(cx);
        }
        self.close_extra(w, cx);
        self.settings.recording = None;
        self.settings.key_notice = None;
        self.settings.picker = None;
        if self.settings.category == Ai {
            self.leave_model_preferences(w, cx);
        }
    }
    fn finish_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave_category(w, cx);
        self.settings
            .search
            .update(cx, |v, cx| v.set_value("", w, cx));
        self.settings.window = None;
        self.settings.category = Appearance;
        cx.notify();
    }
    pub(crate) fn toggle_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings.window {
            if handle == w.window_handle() {
                self.finish_settings(w, cx);
                w.remove_window();
            } else if handle.update(cx, |_, win, _| win.activate_window()).is_ok() {
                return;
            } else {
                self.settings.window = None;
                self.toggle_settings(w, cx);
            }
            return;
        }
        if self.pending {
            return;
        }
        let owner = cx.entity();
        cx.defer(move |cx| {
            if owner.read(cx).settings.window.is_some() {
                return;
            }
            let weak = owner.downgrade();
            let result = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some(crate::locale::tr("设置 · 墨页").into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(660.), px(440.))),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(820.), px(620.)),
                        cx,
                    ))),
                    ..Default::default()
                },
                move |win, cx| {
                    owner.update(cx, |s, cx| {
                        s.settings.window = Some(win.window_handle());
                        win.focus(&s.settings.focus);
                        cx.notify();
                    });
                    let editor = owner.downgrade();
                    win.on_window_should_close(cx, move |w, cx| {
                        let _ = editor.update(cx, |s, cx| s.finish_settings(w, cx));
                        true
                    });
                    let search = owner.read(cx).settings.search.clone();
                    let view = cx.new(|cx| {
                        cx.subscribe_in(
                            &search,
                            win,
                            |view: &mut SettingsWindow, _, event: &InputEvent, w, cx| {
                                if matches!(event, InputEvent::Change) {
                                    let _ = view.0.update(cx, |s, cx| {
                                        let q = s.settings.filter(cx);
                                        // Never discard a credential draft or launch external tools while typing.
                                        if !q.is_empty()
                                            && s.settings.window == Some(w.window_handle())
                                            && s.settings.extras.tool.is_none()
                                            && s.settings.category != Ai
                                            && let Some((cat, None)) = search::destinations()
                                                .find(|&(c, t)| search::hit(c, t, &q).is_some())
                                            && cat != Ai
                                            && cat != s.settings.category
                                        {
                                            s.select_settings(cat, None, w, cx);
                                            w.focus(&s.settings.search.read(cx).focus_handle(cx));
                                        }
                                    });
                                }
                                cx.notify()
                            },
                        )
                        .detach();
                        cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                        cx.observe_release_in(&owner, win, |_, _, w, _| w.remove_window())
                            .detach();
                        SettingsWindow(owner.downgrade())
                    });
                    cx.new(|cx| Root::new(view, win, cx))
                },
            );
            if let Err(err) = result {
                let _ = weak.update(cx, |s, cx| {
                    s.settings.window = None;
                    s.message = format!("无法打开设置：{err}");
                    cx.notify();
                });
            }
        });
    }
    pub(super) fn select_settings(
        &mut self,
        cat: Category,
        tool: Option<Tool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_category(w, cx);
        self.settings.category = cat;
        if let Some(tool) = tool {
            self.open_extra(tool, w, cx);
        } else if cat == Fonts && self.settings.names.is_empty() {
            let mut names = cx.text_system().all_font_names();
            names.retain(|n| !n.starts_with('.') || n == ".SystemUIFont");
            names.sort_by_cached_key(|n| n.to_lowercase());
            self.settings.values.normalize(&names);
            self.settings.names = names;
        } else if cat == Ai {
            self.begin_model_preferences(w, cx);
        }
        cx.notify();
    }
    fn settings_view(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let current = s.extras.tool.map(Tool::name).unwrap_or(s.category.label());
        let mut nav = div()
            .id("preferences-nav")
            .w(px(184.))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .bg(ink::sidebar())
            .border_r_1()
            .border_color(ink::line());
        let q = s.filter(cx);
        nav = nav.child(div().py_2().child(Input::new(&s.search).w_full()));
        let mut count = 0;
        for (cat, tool) in search::destinations() {
            let Some(term) = search::hit(cat, tool, &q) else {
                continue;
            };
            count += 1;
            let label = tool.map(Tool::name).unwrap_or(cat.label());
            if !q.is_empty() {
            } else if tool == Some(Tool::Plugins) {
                nav = nav.child(section("扩展与同步"));
            } else if tool.is_none() && cat == Appearance {
                nav = nav.child(section("偏好设置"));
            } else if cat == Maintenance {
                nav = nav.child(section("系统"));
            }
            nav = nav.child(
                div()
                    .id(label)
                    .rounded_md()
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(ink::hover()))
                    .when(label == current, |d| {
                        d.bg(ink::active())
                            .text_color(ink::accent())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(crate::locale::tr(label))
                    .when(!q.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(ink::accent())
                                .bg(ink::active())
                                .child(crate::locale::tr(term)),
                        )
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if label != current || s.settings.picker.is_some() {
                            s.select_settings(cat, tool, w, cx);
                        }
                    })),
            );
        }
        div()
            .size_full()
            .flex()
            .text_sm()
            .bg(ink::paper())
            .text_color(ink::text())
            .track_focus(&s.focus)
            .on_action(cx.listener(|s, _: &Finish, w, cx| s.toggle_settings(w, cx)))
            .on_action(cx.listener(|s, _: &CloseNote, w, cx| s.toggle_settings(w, cx)))
            .on_action(cx.listener(|_, _: &Preferences, w, _| w.activate_window()))
            .child(nav.when(count == 0, |d| d.child(crate::locale::tr("没有匹配的设置"))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .p_4()
                    .gap_3()
                    .child(
                        row()
                            .border_b_1()
                            .border_color(ink::line())
                            .pb_3()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::locale::tr(current)),
                            )
                            .child(
                                button("完成")
                                    .bg(ink::active())
                                    .on_click(cx.listener(|s, _, w, cx| s.toggle_settings(w, cx))),
                            ),
                    )
                    .child(self.preferences_panel(cx)),
            )
    }
}
