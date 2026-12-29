use super::panels::Edge;
use super::*;
use crate::editor::writing::Reveal::{Assistant as AiEdge, Bottom, Directory, Top};

use super::preview::table;
use gpui_component::scroll::{Scrollbar, ScrollbarShow};
// A single fixed layer behind the scroll pane, independent of document length.
fn paper_grain() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, w, _| {
            let mut shade = ink::text();
            let mut x = 3.;
            let mut seed = 41u32;
            while x + 1. < f32::from(bounds.size.width) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                shade.a = 0.01 + (seed >> 28) as f32 * 0.0008;
                w.paint_quad(fill(
                    Bounds::new(
                        bounds.origin + point(px(x), px(0.)),
                        size(px(0.7), bounds.size.height),
                    ),
                    shade,
                ));
                x += 3. + ((seed >> 16) % 6) as f32;
            }
        },
    )
    .absolute()
    .size_full()
}
impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_start = std::time::Instant::now();
        self.prepare_background(window, cx);
        self.prepare_links(cx);
        let wallpaper = self.settings.background_layer();
        let has_wallpaper = wallpaper.is_some();
        let texture = !has_wallpaper && self.settings.values.textured();
        self.prepare_layout(window);
        let g = self.geometry(window);
        self.schedule_math(cx);
        let focused = self.tools.writing.focus;
        let reveal = self.tools.writing.reveal;
        let (left, right) = self.overlay_widths(window);
        let visible = self.layout_cache.range.clone();
        let total = if self.raw { 1 } else { self.blocks.len() };
        // Keep the focused input mounted for IME and keyboard events.
        let pinned = self.active.filter(|i| *i < total && !visible.contains(i));
        let leading = match pinned.filter(|i| *i < visible.start) {
            Some(i) => usize::from(i > 0) + 1 + usize::from(i + 1 < visible.start),
            None => usize::from(visible.start > 0),
        };
        let rows = self.layout_cache.rows();
        let count = rows.len();
        let prefs = &self.settings.values;
        let entity = cx.entity();
        let mut page = div()
            // Measure wrapped text at the paper width, not the wider scroll pane.
            .w(px(g.page_width.min(prefs.width())))
            .max_w_full()
            .min_h_full()
            .when(!has_wallpaper && !texture, |d| d.bg(prefs.page_color()))
            .flex_shrink_0()
            .px_8()
            .pt(px(self.layout_cache.pad()))
            .pb(self.page_bottom_padding())
            .font_family(prefs.fonts[1].clone())
            .text_size(px(prefs.size()))
            .line_height(px(prefs.height(0)))
            .flex()
            .flex_col()
            .on_children_prepainted(move |items, w, cx| {
                let items = &items[leading..leading + count];
                entity.update(cx, |s, cx| {
                    s.page_layout(items, w, cx);
                    s.timing.frame(render_start.elapsed());
                });
                #[cfg(feature = "layout-test")]
                if std::env::var_os("MOYINK_LAYOUT_TEST").is_some() {
                    let width = items[0].size.width;
                    let viewport = w.viewport_size().width;
                    eprintln!(
                        "layout: viewport={viewport:?} content={width:?} rendered={count}/{total}"
                    );
                    let expected = (viewport - px(panels::DEFAULT_DIRECTORY + panels::GRIP))
                        .min(px(820.))
                        - px(64.);
                    if (width - expected).abs() > px(2.) {
                        std::process::exit(1);
                    }
                }
            });
        let mut from = 0;
        for i in pinned
            .filter(|i| *i < visible.start)
            .into_iter()
            .chain(rows)
            .chain(pinned.filter(|i| *i >= visible.end))
        {
            if from < i && !(visible.contains(&i) && from >= visible.start) {
                page = page.child(self.layout_cache.spacer(from..i));
            }
            from = i + 1;

            let mut body = div().w_full().min_w_0();
            let b = &self.blocks[i];
            let covered = !self.raw
                && b.inline.is_none()
                && self.selected_doc().is_some_and(|r| {
                    let at = self.block_start(i);
                    r.start < at + b.source.len() && r.end > at
                });
            if let Some(hit) = self.search_block(i, cx) {
                body = body.child(hit);
            } else if covered && self.active != Some(i) {
                body = body.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .bg(ink::selection())
                        .px_3()
                        .py_2()
                        .child(self.doc[b.source.clone()].to_owned())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| s.edit(i, false, w, cx)),
                        ),
                );
            } else if !self.raw && !b.rows.is_empty() {
                body = body.child(table(b, i, Some((self, cx)), prefs));
            } else if !self.raw && !b.fields.is_empty() {
                body = body.child(self.list_view(i, cx));
            } else if !self.raw
                && ((b.inline.is_some() && b.references.is_empty())
                    || self.active == Some(i) && self.live.is_some())
            {
                body = body.child(self.inline_view(i, self.focus.is_focused(window), cx));
            } else if self.active == Some(i) || self.raw {
                body = body.child(
                    div()
                        .font_family(prefs.fonts[2].clone())
                        .child(Input::new(&self.entry)),
                );
            } else {
                let content = self.preview_block(b, i, self.block_start(i), cx);
                body = body.child(
                    div()
                        .id(("paragraph", i))
                        .min_w_0()
                        .w_full()
                        .flex_shrink_0()
                        .cursor_text()
                        .rounded_md()
                        .hover(|d| d.bg(ink::hover()))
                        .child(content)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| s.edit(i, false, w, cx)),
                        ),
                );
            }
            if !self.raw {
                for item in self.formulas.captions.at(i) {
                    let duplicate = self.formulas.captions.get(&item.key).is_none();
                    body = body.child(
                        div()
                            .text_center()
                            .text_xs()
                            .pb_2()
                            .text_color(if duplicate {
                                ink::danger()
                            } else {
                                ink::muted()
                            })
                            .child(if duplicate {
                                format!("{} · 标签重复，请添加独立标签", item.number)
                            } else {
                                item.number.clone()
                            }),
                    );
                }
            }
            if prefs.paragraph_focus
                && !self.raw
                && !self.tools.open
                && self.active.is_some()
                && self.active != Some(i)
                && self.span.is_none()
            {
                body = body.opacity(1. - prefs.dim as f32 / 100.);
            }
            page = page.child(self.block_row(i, body, cx));
        }
        if from < total {
            page = page.child(self.layout_cache.spacer(from..total));
        }
        let title_left = px(if !cfg!(target_os = "macos") || window.is_fullscreen() {
            4.
        } else {
            88.
        });
        let title_width = window.viewport_size().width
            - title_left
            - px(if !cfg!(target_os = "macos") {
                126.
            } else if window.is_fullscreen() {
                20.
            } else {
                8.
            });
        let tool = icons::tool;
        #[cfg(not(target_os = "macos"))]
        let menu = Some(
            div()
                .w_full()
                .h(px(28.))
                .flex_shrink_0()
                .bg(ink::paper())
                .child(self.menu_bar.clone()),
        );
        #[cfg(target_os = "macos")]
        let menu: Option<Div> = None;
        let root = div()
            .size_full()
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if s.tools.writing.focus
                    && e.pressed_button.is_none()
                    && !s.library.open
                    && s.nav.mode.is_none()
                    && s.naming.is_none()
                {
                    let (left, right) = s.overlay_widths(w);
                    if s.tools
                        .writing
                        .edge(e.position, w.viewport_size(), left, right)
                    {
                        cx.notify();
                    }
                }
                if s.panel_move(e, cx) {
                    return;
                }
                if let Some((idx, col, x, width)) = s.grid_state.resizing {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.grid_state.resizing = None;
                        return;
                    }
                    s.grid_state.widths.insert(
                        (idx, col),
                        (width + f32::from(e.position.x - x)).clamp(56., 900.),
                    );
                    cx.notify();
                } else {
                    s.resize_move(e, w, cx);
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.stop_panels(cx);
                    s.grid_state.resizing = None;
                    s.resize_end(w, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.stop_panels(cx);
                    s.grid_state.resizing = None;
                    s.resize_end(w, cx);
                    if let Some(l) = &mut s.live {
                        l.drag = false;
                        cx.notify();
                    }
                }),
            )
            .when(
                !self.proposing() && self.hint().is_some() && self.focus.is_focused(window),
                |d| {
                    d.key_context("GhostSuggestion")
                        .on_action(cx.listener(|s, _: &PreviousHint, _, cx| s.cycle_hint(true, cx)))
                        .on_action(cx.listener(|s, _: &NextHint, _, cx| s.cycle_hint(false, cx)))
                        .on_action(
                            cx.listener(|s, _: &AcceptGhost, w, cx| s.accept_hint(false, w, cx)),
                        )
                        .on_action(
                            cx.listener(|s, _: &AcceptPiece, w, cx| s.accept_hint(true, w, cx)),
                        )
                },
            )
            .when(self.proposing() && self.focus.is_focused(window), |d| {
                d.key_context("MathChoices")
                    .on_action(cx.listener(|s, _: &CompleteMath, _, cx| s.accept_choice(None, cx)))
            })
            .when(
                !self.proposing() && self.live.as_ref().is_some_and(|l| l.part.is_some()),
                |d| {
                    d.key_context("MoyinkField")
                        .on_action(cx.listener(|s, _: &NextField, w, cx| s.tab_field(false, w, cx)))
                        .on_action(cx.listener(|s, _: &PrevField, w, cx| s.tab_field(true, w, cx)))
                },
            )
            .on_key_down(cx.listener(Self::live_key))
            .flex()
            .flex_col()
            .bg(ink::paper())
            .text_color(ink::text());
        if self.embedded {
            return root
                .on_action(cx.listener(|s, _: &Finish, w, cx| {
                    s.finish(cx);
                    w.focus(&s.focus);
                    cx.stop_propagation();
                }))
                .on_action(cx.listener(|s, _: &Bold, w, cx| s.format_selection("**", w, cx)))
                .on_action(cx.listener(|s, _: &Italic, w, cx| s.format_selection("*", w, cx)))
                .on_action(cx.listener(|s, _: &Link, w, cx| s.format_selection("[", w, cx)))
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .children(wallpaper)
                        .child(
                            div()
                                .id("secondary-sheet")
                                .flex()
                                .flex_col()
                                .items_center()
                                .flex_1()
                                .min_h_0()
                                .min_w_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.sheet)
                                .on_scroll_wheel(cx.listener(Self::wheel))
                                .child(page),
                        )
                        .child(Scrollbar::vertical(&self.sheet).id("secondary-scroll")),
                )
                .children(self.toolbar(window, cx))
                .when(self.nav.mode.is_some(), |d| {
                    d.child(self.nav_view(window, cx))
                })
                .children(self.picture_preview(window, cx))
                .into_any_element();
        }
        let mut header = (!focused || reveal == Some(Top)).then(|| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .when(focused, |bar| bar.absolute().top_0().left_0().occlude())
                .child(
                    TitleBar::new()
                        .on_close_window(
                            cx.listener(|s, _, w, cx| s.request_exit(Exit::Window, w, cx)),
                        )
                        .h(px(TITLE_HEIGHT))
                        .pl(title_left)
                        .pr_2()
                        .bg(ink::paper())
                        .border_color(ink::line())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .w_full()
                                .max_w(title_width)
                                .min_w_0()
                                .gap_1()
                                .when(cfg!(feature = "layout-test"), |bar| {
                                    bar.on_children_prepainted(|items, w, _| {
                                        if std::env::var_os("MOYINK_TABS_TEST").is_some() {
                                            let right = items.last().unwrap().right();
                                            assert!(
                                                right <= w.viewport_size().width,
                                                "tools clipped at {right:?}"
                                            );
                                        }
                                    })
                                })
                                .child(tool("panel", "目录", self.visible).on_click(
                                    cx.listener(|s, _, w, cx| s.sidebar_toggle(&Sidebar, w, cx)),
                                ))
                                .child(self.tab_strip(cx))
                                // Keep a draggable area even when tabs overflow.
                                .child(div().w(px(18.)).h(px(30.)).flex_shrink_0())
                                .children(prefs.visible_actions().map(|a| {
                                    use settings::title::TitleAction as T;
                                    match a {
                                        T::Find => tool("search", "查找", self.tools.open)
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.show_search(false, w, cx)
                                            })),
                                        T::Source => tool(
                                            "code",
                                            if self.raw { "预览" } else { "源码" },
                                            self.raw,
                                        )
                                        .on_click(
                                            cx.listener(|s, _, w, cx| s.toggle(&Toggle, w, cx)),
                                        ),
                                        T::Open => tool("folder", "打开", false).on_click(
                                            cx.listener(|s, _, w, cx| s.open(&Open, w, cx)),
                                        ),
                                        T::Save => tool("save", "保存", self.dirty).on_click(
                                            cx.listener(|s, _, w, cx| s.save(&Save, w, cx)),
                                        ),
                                        T::Agent => tool("agent", "AI", self.ai_open()).on_click(
                                            cx.listener(|s, _, w, cx| {
                                                s.toggle_ai(false, false, w, cx)
                                            }),
                                        ),
                                    }
                                }))
                                .child(
                                    div()
                                        .w(px(1.))
                                        .h(px(16.))
                                        .mx_1()
                                        .bg(ink::line())
                                        .flex_shrink_0(),
                                )
                                .child(
                                    tool("right-panel", "右侧面板", self.right_visible())
                                        .on_click(cx.listener(|s, _, w, cx| s.toggle_right(w, cx))),
                                )
                                .child(
                                    tool("prefs", "设置", self.settings.window.is_some()).on_click(
                                        cx.listener(|s, _, w, cx| s.toggle_settings(w, cx)),
                                    ),
                                ),
                        ),
                )
                .children(menu)
        });
        root.on_action(cx.listener(Self::save))
            .on_action(cx.listener(|s, _: &Immersive, w, cx| s.immersive(w, cx)))
            .on_action(cx.listener(|s, _: &ParagraphFocus, _, cx| s.paragraph_focus(cx)))
            .on_action(cx.listener(|s, _: &Typewriter, _, cx| s.typewriter(cx)))
            .on_action(cx.listener(|s, _: &EnlargeText, _, cx| s.zoom_text(10, cx)))
            .on_action(cx.listener(|s, _: &ReduceText, _, cx| s.zoom_text(-10, cx)))
            .on_action(cx.listener(|s, _: &ResetText, _, cx| s.zoom_text(0, cx)))
            .on_action(cx.listener(|s, _: &Commands, w, cx| {
                s.navigate(navigator::Mode::Commands, None, w, cx)
            }))
            .on_action(cx.listener(|s, _: &SplitRight, w, cx| s.open_split(None, 0, w, cx)))
            .on_action(cx.listener(|s, _: &SplitBelow, w, cx| s.open_split(None, 1, w, cx)))
            .on_action(cx.listener(|s, _: &Detach, w, cx| s.open_split(None, 2, w, cx)))
            .on_action(
                cx.listener(|s, _: &Graph, w, cx| s.navigate(navigator::Mode::Graph, None, w, cx)),
            )
            .on_action(cx.listener(|s, _: &Citations, w, cx| s.cite(w, cx)))
            .on_action(cx.listener(|s, _: &NoteTemplates, w, cx| {
                s.navigate(navigator::Mode::Templates, None, w, cx)
            }))
            .on_action(
                cx.listener(|s, _: &NoteTags, w, cx| {
                    s.navigate(navigator::Mode::Tags, None, w, cx)
                }),
            )
            .on_action(
                cx.listener(|s, _: &ImportDoi, w, cx| {
                    s.navigate(navigator::Mode::Doi, None, w, cx)
                }),
            )
            .on_action(cx.listener(|s, _: &Zotero, _, cx| s.import_bib(None, None, cx)))
            .on_action(cx.listener(|s, _: &Bibliography, w, cx| s.bibliography(w, cx)))
            .on_action(
                cx.listener(|s, _: &BibGB, w, cx| s.bibliography_style(bib::Style::Gb, w, cx)),
            )
            .on_action(
                cx.listener(|s, _: &BibIEEE, w, cx| s.bibliography_style(bib::Style::Ieee, w, cx)),
            )
            .on_action(
                cx.listener(|s, _: &BibAPA, w, cx| s.bibliography_style(bib::Style::Apa, w, cx)),
            )
            .on_action(cx.listener(|s, _: &EquationRef, w, cx| s.equation_reference(w, cx)))
            .on_action(
                cx.listener(|s, _: &ExportPdf, _, cx| s.export_note(export::Format::Pdf, cx)),
            )
            .on_action(
                cx.listener(|s, _: &ExportWord, _, cx| s.export_note(export::Format::Word, cx)),
            )
            .on_action(
                cx.listener(|s, _: &ExportTex, _, cx| s.export_note(export::Format::Tex, cx)),
            )
            .on_action(cx.listener(|s, _: &CaptionRef, w, cx| s.caption_reference(w, cx)))
            .on_action(
                cx.listener(|s, _: &QuickOpen, w, cx| {
                    s.navigate(navigator::Mode::Open, None, w, cx)
                }),
            )
            .on_action(cx.listener(|s, _: &NoteLinks, w, cx| s.show_reference(true, w, cx)))
            .on_action(cx.listener(|s, _: &Assistant, w, cx| s.toggle_ai(false, false, w, cx)))
            .on_action(cx.listener(|s, _: &AskSelection, w, cx| s.toggle_ai(true, false, w, cx)))
            .on_action(cx.listener(|s, _: &RewriteSelection, w, cx| s.toggle_ai(true, true, w, cx)))
            .on_action(cx.listener(|s, _: &Preferences, w, cx| s.toggle_settings(w, cx)))
            .on_action(cx.listener(|s, _: &CloseNote, w, cx| s.close_at(s.tabs.index, w, cx)))
            .on_action(cx.listener(|s, _: &PinTab, _, cx| s.pin_tab(s.tabs.index, cx)))
            .on_action(cx.listener(|s, _: &ReopenTab, w, cx| s.reopen_tab(w, cx)))
            .on_action(cx.listener(|s, _: &CloseOthers, w, cx| s.close_others(s.tabs.index, w, cx)))
            .on_action(cx.listener(|s, _: &NewTab, w, cx| s.new_tab(w, cx)))
            .on_action(cx.listener(|s, _: &NextTab, w, cx| s.cycle(false, w, cx)))
            .on_action(cx.listener(|s, _: &PrevTab, w, cx| s.cycle(true, w, cx)))
            .on_action(cx.listener(|s, _: &Recent, w, cx| s.show_recent(w, cx)))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::folder))
            .on_action(cx.listener(Self::sidebar_toggle))
            .on_action(cx.listener(Self::toggle))
            .on_action(cx.listener(|s, _: &Find, w, cx| s.show_search(false, w, cx)))
            .on_action(cx.listener(|s, _: &FindFolder, w, cx| s.show_library(false, w, cx)))
            .on_action(cx.listener(|s, _: &EditTimeline, w, cx| {
                s.navigate(navigator::Mode::Timeline, None, w, cx)
            }))
            .on_action(cx.listener(|s, _: &Proofread, w, cx| {
                s.navigate(navigator::Mode::Proof, None, w, cx)
            }))
            .on_action(cx.listener(|s, _: &PictureList, w, cx| {
                s.navigate(navigator::Mode::Images, None, w, cx)
            }))
            .on_action(cx.listener(|s, _: &Versions, w, cx| s.show_library(true, w, cx)))
            .on_action(cx.listener(|s, _: &Replace, w, cx| s.show_search(true, w, cx)))
            .on_action(cx.listener(|s, _: &FindNext, _, cx| s.step_match(false, cx)))
            .on_action(cx.listener(|s, _: &FindPrev, _, cx| s.step_match(true, cx)))
            .on_action(cx.listener(|s, _: &Outline, w, cx| s.show_outline(true, w, cx)))
            .on_action(cx.listener(|s, _: &Bold, w, cx| s.format_selection("**", w, cx)))
            .on_action(cx.listener(|s, _: &Italic, w, cx| s.format_selection("*", w, cx)))
            .on_action(cx.listener(|s, _: &Link, w, cx| s.format_selection("[", w, cx)))
            .on_action(cx.listener(|s, _: &Finish, w, cx| {
                if !s.multi.ranges.is_empty() {
                    s.multi = Default::default();
                    cx.notify();
                    return;
                }
                if s.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                    return;
                }
                if s.nav.mode.is_some() {
                    s.close_nav(w, cx);
                    return;
                }
                if s.library.open {
                    s.close_library(w, cx);
                    return;
                }
                if s.focus.is_focused(w) && s.cancel_choices() {
                    cx.notify();
                    return;
                }
                if s.cancel_ai_hint() && s.focus.is_focused(w) {
                    cx.notify();
                    return;
                }
                if s.tools.writing.focus {
                    s.immersive(w, cx);
                    cx.notify();
                } else if s.ai_open() {
                    s.toggle_ai(false, false, w, cx);
                    return;
                } else if s.cancel_choices() {
                    cx.notify();
                } else if s.tools.open {
                    s.tools.close();
                    cx.notify();
                } else if s.naming.take().is_none() {
                    s.finish(cx);
                } else {
                    cx.notify();
                }
                w.focus(&s.focus);
            }))
            .children(header.take_if(|_| !focused))
            .when(
                !focused
                    && !self.raw
                    && self.reader.is_none()
                    && !self.tools.open
                    && prefs.format_enabled
                    && prefs.format_actions.iter().any(|(_, on)| *on),
                |d| d.child(self.format_bar(cx)),
            )
            .when(self.tools.open, |d| d.child(self.search_bar(cx)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(g.left > 0., |d| {
                        d.child(self.sidebar(g.left, cx))
                            .child(self.grip(Edge::Directory, g, cx))
                    })
                    .when(!focused && self.reader.is_some(), |d| {
                        d.child(self.pdf_panel(window, cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .on_children_prepainted({
                                let owner = cx.entity();
                                move |items, _, cx| {
                                    if let (Some(a), Some(b)) = (items.first(), items.last()) {
                                        owner
                                            .read(cx)
                                            .panels
                                            .height
                                            .set(f32::from(b.bottom() - a.top()));
                                    }
                                }
                            })
                            .when(g.split == Some(Edge::Vertical), |d| d.flex_col())
                            .child(
                                // The thumb stays attached to the pane, outside its scrolling content.
                                div()
                                    .relative()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .when(g.split.is_some(), |d| d.flex_basis(relative(g.ratio)))
                                    .children(wallpaper)
                                    .when(texture, |d| {
                                        d.bg(prefs.page_color()).child(paper_grain())
                                    })
                                    .child(
                                        div()
                                            .id("sheet")
                                            .on_scroll_wheel(cx.listener(Self::wheel))
                                            .min_h_0()
                                            .on_drop(cx.listener(|s, t: &tabs::DragTab, w, cx| {
                                                if !s.valid_drag(t) {
                                                    return;
                                                }
                                                let pos = w.mouse_position();
                                                let below = pos.y > w.viewport_size().height * 0.72;
                                                s.open_split(Some(t.0), usize::from(below), w, cx);
                                            }))
                                            .when(!has_wallpaper && !texture, |d| {
                                                d.bg(prefs.margin_color())
                                            })
                                            .on_drop(cx.listener(Self::drop_images))
                                            .drag_over::<ExternalPaths>(|d, _, _, _| {
                                                d.bg(ink::active())
                                            })
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .min_w_0()
                                            .flex_1()
                                            .overflow_y_scroll()
                                            .track_scroll(&self.sheet)
                                            .child(page),
                                    )
                                    .child(
                                        Scrollbar::vertical(&self.sheet)
                                            .id("sheet-scrollbar")
                                            .scrollbar_show(ScrollbarShow::Always),
                                    ),
                            )
                            .when_some(self.split.as_ref().filter(|_| !focused), |d, p| {
                                d.child(self.grip(g.split.unwrap(), g, cx)).child(
                                    div()
                                        .flex_1()
                                        .flex_basis(relative(1. - g.ratio))
                                        .min_h_0()
                                        .min_w_0()
                                        .border_1()
                                        .border_color(ink::line())
                                        .child(p.pane.clone()),
                                )
                            }),
                    )
                    .when(g.right > 0., |d| {
                        d.child(self.grip(Edge::AiPanel, g, cx))
                            .child(self.right_panel(g.right, cx))
                    }),
            )
            .children(header)
            .when(focused && reveal == Some(Directory), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .flex()
                        .occlude()
                        .shadow_lg()
                        .child(self.sidebar(left, cx)),
                )
            })
            .when(focused && reveal == Some(AiEdge) && right > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .flex()
                        .occlude()
                        .shadow_lg()
                        .child(self.right_panel(right, cx)),
                )
            })
            .when(!focused || reveal == Some(Bottom), |d| {
                d.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .bg(ink::paper())
                        .group("status-strip")
                        .when(focused, |bar| bar.absolute().left_0().bottom_0().occlude())
                        .text_xs()
                        .text_color(ink::muted())
                        .border_t_1()
                        .border_color(ink::line())
                        .px_2()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(self.model_badge(window, cx))
                        .when(
                            matches!(
                                self.updates,
                                app::updates::Update::Available(_)
                                    | app::updates::Update::Ready(..)
                            ),
                            |bar| {
                                bar.child(
                                    tool("update", "有可用更新", true).size(px(22.)).on_click(
                                        cx.listener(|s, _, w, cx| {
                                            s.show_command_page(
                                                settings::command_pages().count() - 1,
                                                w,
                                                cx,
                                            )
                                        }),
                                    ),
                                )
                            },
                        )
                        .child(div().flex_1().min_w_0().truncate().child(
                            if matches!(self.message.as_str(), "就绪" | "没有更改" | "已保存")
                            {
                                String::new()
                            } else {
                                crate::locale::display(&self.message).to_owned()
                            },
                        ))
                        .when(!focused && self.path.is_some(), |d| {
                            d.child(
                                tool("versions", "历史", false)
                                    .opacity(0.)
                                    .group_hover("status-strip", |d| d.opacity(1.))
                                    .size(px(22.))
                                    .on_click(
                                        cx.listener(|s, _, w, cx| s.show_library(true, w, cx)),
                                    ),
                            )
                        })
                        .when(
                            !focused && self.path.is_some() && self.tree.is_some(),
                            |d| {
                                d.child(
                                    tool("links", "链接", false)
                                        .opacity(0.)
                                        .group_hover("status-strip", |d| d.opacity(1.))
                                        .size(px(22.))
                                        .on_click(
                                            cx.listener(|s, _, w, cx| {
                                                s.show_reference(true, w, cx)
                                            }),
                                        ),
                                )
                            },
                        )
                        .when(focused, |d| {
                            d.child(
                                tool("exit-focus", "退出沉浸", false)
                                    .size(px(22.))
                                    .on_click(cx.listener(|s, _, w, cx| s.immersive(w, cx))),
                            )
                        })
                        .when(!focused, |d| {
                            d.child(
                                div()
                                    .mx_2()
                                    .max_w(window.viewport_size().width * 0.29)
                                    .min_w_0()
                                    .truncate()
                                    .child(self.statistics(cx)),
                            )
                        }),
                )
            })
            .when(!focused, |d| d.children(self.toolbar(window, cx)))
            .children(self.inline_review(cx))
            .when(self.library.open, |d| {
                d.child(self.library_panel(window, cx))
            })
            .when(self.nav.mode.is_some(), |d| {
                d.child(self.nav_view(window, cx))
            })
            .children(self.picture_preview(window, cx))
            .children(self.guide_panel(cx))
            .when_some(self.moving_panel(), |d, vertical| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .when(vertical, |s| s.cursor(CursorStyle::ResizeUpDown))
                        .when(!vertical, |s| s.cursor_col_resize()),
                )
            })
            .into_any_element()
    }
}
