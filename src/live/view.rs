use super::*;

const BOTTOM_CLEARANCE: f32 = 56.;

fn follow_delta(bounds: Bounds<Pixels>, y: Pixels, height: Pixels) -> Pixels {
    let spare = (bounds.size.height - height).max(px(0.));
    let bottom = bounds.bottom() - px(BOTTOM_CLEARANCE).min(spare * 0.6);
    if y < bounds.top() {
        bounds.top() - y + px(12.).min(spare * 0.4)
    } else if y + height > bottom {
        bottom - y - height
    } else {
        px(0.)
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::follow_delta;
    use gpui::{Bounds, point, px, size};
    #[test]
    fn last_line_clears_bottom_bar() {
        let bounds = Bounds::new(point(px(0.), px(40.)), size(px(800.), px(600.)));
        let height = px(30.);
        for y in [px(608.), px(610.), px(640.)] {
            let dy = follow_delta(bounds, y, height);
            assert_eq!(y + height + dy, bounds.bottom() - px(56.));
        }
        assert_eq!(follow_delta(bounds, px(300.), height), px(0.));
    }
    #[test]
    fn tiny_pane_keeps_whole_line_visible() {
        let bounds = Bounds::new(point(px(0.), px(40.)), size(px(800.), px(38.)));
        for y in [px(20.), px(76.)] {
            let top = y + follow_delta(bounds, y, px(30.));
            assert!(top >= bounds.top() && top + px(30.) <= bounds.bottom());
            assert_eq!(follow_delta(bounds, top, px(30.)), px(0.));
        }
    }
}

pub(super) fn style(flags: u16) -> HighlightStyle {
    HighlightStyle {
        font_weight: (flags & BOLD != 0).then_some(FontWeight::BOLD),
        font_style: (flags & ITALIC != 0).then_some(FontStyle::Italic),
        color: if flags & MARK != 0 {
            Some(ink::muted().into())
        } else if let Some(color) = text_color(flags, ink::dark()) {
            Some(rgb(color).into())
        } else if flags & (CODE | LINK) != 0 {
            Some(ink::accent().into())
        } else {
            None
        },
        background_color: if flags & SELECT != 0 {
            Some(ink::selection().into())
        } else if flags & CODE != 0 {
            Some(ink::code().into())
        } else {
            None
        },
        underline: (flags & (LINK | IME) != 0).then_some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        strikethrough: (flags & STRIKE != 0).then_some(StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    }
}
impl Editor {
    pub(crate) fn page_bottom_padding(&self) -> Pixels {
        let base = px(self.layout_cache.pad().max(BOTTOM_CLEARANCE));
        if self.raw || self.tools.writing.typewriter {
            return base;
        }
        let prefs = &self.settings.values;
        base.max(self.sheet.bounds().size.height * 0.5 - px(prefs.spacing() + 8.))
    }

    pub(crate) fn inline_view(&self, i: usize, focused: bool, cx: &mut Context<Self>) -> Div {
        self.projected_view(i, None, focused, cx)
    }
    pub(crate) fn field_view(&self, i: usize, part: Option<usize>, cx: &mut Context<Self>) -> Div {
        self.projected_view(i, part, true, cx)
    }
    fn projected_view(
        &self,
        i: usize,
        part: Option<usize>,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.active == Some(i) && self.live.as_ref().is_some_and(|l| l.part == part);
        let live = self.live.as_ref().filter(|_| active);
        if let Some(p) = part
            && !active
        {
            let source = &self.doc[self.blocks[i].fields[p].source.clone()];
            if source.contains('$')
                || source.contains("![")
                || source.contains("<br>")
                || source.contains("\\|")
            {
                let mut d = div().w_full().min_w_0().cursor_text();
                for b in blocks(source) {
                    let field = &self.blocks[i].fields[p];
                    let mut base =
                        self.block_start(i) + (field.source.start - self.blocks[i].source.start);
                    if self.active == Some(i)
                        && self.range().end <= field.source.start
                        && let Some(current) = &self.live
                    {
                        base = base - self.range().len() + current.text().len();
                    }
                    d = d.child(self.preview_block(&b, i, base + b.source.start, cx));
                }
                return d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, w, cx| s.edit_part(i, Some(p), false, w, cx)),
                );
            }
        }
        let start = self.block_start(i);
        let selected = self.selected_doc().filter(|_| part.is_none()).map(|r| {
            let len = live.map_or(self.blocks[i].source.len(), |l| l.text().len());
            r.start.saturating_sub(start).min(len)..r.end.saturating_sub(start).min(len)
        });
        let view = match live {
            Some(l) => Rc::new(project(
                l.text(),
                (focused || l.marked.is_some()).then_some(l.state.cursor),
                selected.clone().unwrap_or_else(|| l.state.selection()),
                l.marked.clone(),
            )),
            None if selected.as_ref().is_some_and(|r| !r.is_empty()) => Rc::new(project(
                &self.doc[self.blocks[i].source.clone()],
                None,
                selected.unwrap(),
                None,
            )),
            None => match part {
                Some(p) => Rc::new(project(
                    &self.doc[self.blocks[i].fields[p].source.clone()],
                    None,
                    0..0,
                    None,
                )),
                None => self.blocks[i].inline.as_ref().unwrap().clone(),
            },
        };
        let lang = live
            .filter(|l| l.part.is_none())
            .and_then(|l| crate::ui::code::language(l.text()))
            .map(|(_, lang)| lang);
        let prefs = &self.settings.values;
        let height = px(prefs.height(view.heading));
        let ghost = live.and_then(|l| self.hint().map(|g| (view.visible(l.cursor()), g)));
        let ghost_range = ghost.map_or(0..0, |(at, g)| at..at + g.len());
        let len = live.map_or(self.blocks[i].source.len(), |l| l.text().len());
        let extras: Vec<_> = self
            .multi
            .ranges
            .iter()
            .skip(1)
            .filter(|r| {
                self.live.as_ref().is_none_or(|l| l.marked.is_none())
                    && part.is_none()
                    && r.start >= start
                    && r.end <= start + len
            })
            .map(|r| r.start - start..r.end - start)
            .collect();
        let build = || {
            let mut label = view.text.clone();
            if label.is_empty() || label.ends_with('\n') {
                label.push('\u{200b}');
            }
            let mut marks = if let Some(lang) =
                lang.filter(|_| view.runs.is_empty() && label.len() <= 100_000)
            {
                crate::ui::code::live_marks(&label, lang)
            } else {
                math_input::highlights(&view, live)
            };
            for r in extras.iter().filter(|r| !r.is_empty()) {
                marks.push((
                    view.visible(r.start)..view.visible(r.end),
                    HighlightStyle {
                        background_color: Some(ink::selection().into()),
                        ..Default::default()
                    },
                ));
            }
            if !extras.is_empty() {
                marks.sort_by_key(|(r, _)| r.start);
                let mut end = 0;
                marks.retain_mut(|(r, _)| {
                    r.start = r.start.max(end);
                    end = end.max(r.end);
                    r.start != r.end
                });
            }
            if let Some((at, g)) = ghost {
                label.insert_str(at, g);
                let mut right = Vec::new();
                for (r, style) in &mut marks {
                    if r.start >= at {
                        r.start += g.len();
                        r.end += g.len();
                    } else if r.end > at {
                        right.push((at + g.len()..r.end + g.len(), style.clone()));
                        r.end = at;
                    }
                }
                marks.extend(right);
                marks.push((
                    ghost_range.clone(),
                    HighlightStyle {
                        color: Some(ink::muted().into()),
                        ..Default::default()
                    },
                ));
                marks.sort_by_key(|(r, _)| r.start);
            }
            let runs = prefs.runs(&label, marks, view.heading > 0, lang.is_some());
            (SharedString::from(label), runs)
        };
        let text = if part.is_none() && !active && self.span.is_none() && extras.is_empty() {
            self.layout_cache.styled(i, &view, build)
        } else {
            let (label, runs) = build();
            StyledText::new(label).with_runs(runs)
        };
        let frame = Frame {
            ghost: ghost_range,
            layout: text.layout().clone(),
            view: view.clone(),
            height,
        };
        let click = frame.clone();
        let drag_frame = frame.clone();
        #[cfg(feature = "layout-test")]
        if i == 1 && part.is_none() {
            SECOND.with(|target| *target.borrow_mut() = Some(frame.clone()));
        }
        #[cfg(feature = "layout-test")]
        if i + 1 == self.blocks.len() && part.is_none() {
            smoke_tests::LAST.with(|target| *target.borrow_mut() = Some(frame.clone()));
        }
        let mut row = div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .cursor_text()
            .when(lang.is_some(), |d| {
                d.pl(px(56.)).text_size(px(prefs.size() - 1.))
            })
            .rounded_md()
            .line_height(height)
            .when(view.heading > 0, |d| {
                d.font_weight(FontWeight::BOLD)
                    .text_size(px(prefs.heading(view.heading)))
            })
            .child(WholeLines(text))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) || part.is_some() {
                    return;
                }
                s.drag_to(i, &drag_frame, e.position, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.multi = Default::default();
                    let at = click.hit(e.position);
                    if e.modifiers.secondary() {
                        let text = if active {
                            s.live.as_ref().unwrap().text().to_owned()
                        } else {
                            let b = &s.blocks[i];
                            let r = part
                                .map(|p| b.fields[p].source.clone())
                                .unwrap_or_else(|| b.source.clone());
                            s.doc[r].to_owned()
                        };
                        if s.follow_pdf(&text, at, w, cx) || s.follow_wiki(&text, at, w, cx) {
                            cx.stop_propagation();
                            return;
                        }
                    }
                    s.cancel_ai_hint();
                    if e.modifiers.shift
                        && !active
                        && part.is_none()
                        && let Some(l) = s.live.as_ref().filter(|l| l.part.is_none())
                    {
                        s.span = Some((s.range().start + l.state.anchor, start + at));
                        cx.notify();
                        return;
                    }
                    s.span = None;
                    if !active {
                        s.edit_part(i, part, false, w, cx);
                    }
                    if let Some(l) = &mut s.live {
                        l.place(at, e.modifiers.shift);
                        l.drag = true;
                        if e.click_count == 2 {
                            let cursor = l.state.cursor;
                            if let Some((start, word)) = l
                                .text()
                                .split_word_bound_indices()
                                .find(|(p, s)| cursor >= *p && cursor < *p + s.len())
                            {
                                let end = start + word.len();
                                l.state.anchor = start;
                                l.state.cursor = end;
                            }
                            l.drag = false;
                        } else if e.click_count >= 3 {
                            l.state.anchor = 0;
                            l.state.cursor = l.text().len();
                            l.drag = false;
                        }
                        w.focus(&s.focus);
                        cx.notify();
                    }
                }),
            );
        if extras.iter().any(|r| r.is_empty()) {
            let f = frame.clone();
            row = row.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        for r in &extras {
                            w.paint_quad(fill(
                                Bounds::new(f.point(r.start), size(px(1.5), height)),
                                ink::accent(),
                            ));
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        if let Some(l) = live {
            let cursor = l.state.cursor;
            let gutter = lang.is_some();
            let caret = self.span.is_none();
            let focus = self.focus.clone();
            let entity = cx.entity();
            row = row
                .bg(if lang.is_some() {
                    ink::code()
                } else {
                    prefs.paragraph_color()
                })
                .when(prefs.show_marker() && self.span.is_none(), |row| {
                    row.relative().child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(8.))
                            .bottom(px(8.))
                            .w(px(2.))
                            .rounded_full()
                            .opacity(0.42)
                            .bg(ink::accent()),
                    )
                })
                .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                    if let Some(l) = s.live.as_mut()
                        && l.drag
                        && e.pressed_button == Some(MouseButton::Left)
                        && let Some(f) = &l.frame
                    {
                        let at = f.hit(e.position);
                        l.place(at, true);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        if let Some(l) = s.live.as_mut() {
                            if l.drag && l.state.selection().is_empty() {
                                s.follow = true;
                                cx.notify();
                            }
                            l.drag = false;
                        }
                    }),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, cx| {
                            w.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, entity.clone()),
                                cx,
                            );
                            if gutter {
                                let viewport = entity.read(cx).sheet.bounds();
                                let style = TextStyle {
                                    color: ink::muted().into(),
                                    ..Default::default()
                                };
                                for (n, (i, _)) in frame.view.text.match_indices('\n').enumerate() {
                                    if i + 1 >= frame.view.text.len() {
                                        break;
                                    }
                                    let y = frame.point(i + 1).y;
                                    if y > viewport.bottom() {
                                        break;
                                    }
                                    if y + height < viewport.top() {
                                        continue;
                                    }
                                    let num = (n + 1).to_string();
                                    let run = style.to_run(num.len());
                                    let line = w.text_system().shape_line(
                                        num.into(),
                                        px(12.),
                                        &[run],
                                        None,
                                    );
                                    let _ = line.paint(
                                        point(bounds.left() + px(44.) - line.width, y),
                                        height,
                                        w,
                                        cx,
                                    );
                                }
                            }
                            if caret && focus.is_focused(w) {
                                let p = frame.point(cursor);
                                w.paint_quad(fill(
                                    Bounds::new(
                                        p + point(px(0.), px(3.)),
                                        size(px(1.5), height - px(6.)),
                                    ),
                                    ink::accent(),
                                ));
                            }
                            entity.update(cx, |s, cx| {
                                if std::mem::take(&mut s.follow) && caret {
                                    let bounds = s.sheet.bounds();
                                    let y = frame.point(cursor).y;
                                    let dy = if s.tools.writing.typewriter {
                                        bounds.top()
                                            + (bounds.size.height - height)
                                                * (s.settings.values.line_position as f32 / 100.)
                                            - y
                                    } else {
                                        follow_delta(bounds, y, height)
                                    };
                                    if dy.abs() > px(0.75)
                                        && bounds.size.height > height
                                        && !s.live.as_ref().is_some_and(|l| l.drag)
                                    {
                                        // Never leave the caret off screen during a long animation.
                                        let mut origin = s.sheet.offset();
                                        let goal = origin.y + dy;
                                        let correction = (bounds.top() - y).max(px(0.))
                                            + (bounds.bottom() - height - y).min(px(0.));
                                        if correction.abs() > px(0.75) {
                                            origin.y = (origin.y + correction)
                                                .clamp(-s.sheet.max_offset().height, px(0.));
                                            s.sheet.set_offset(origin);
                                        }
                                        s.ease_to(goal, w, cx);
                                        cx.notify();
                                    }
                                }
                                if let Some(l) = s.live.as_mut() {
                                    if !l.drag
                                        && (!l.state.selection().is_empty() || s.span.is_some())
                                    {
                                        let point = frame.point(l.state.selection().start);
                                        if s.tools.anchor != Some(point) {
                                            s.tools.anchor = Some(point);
                                            cx.notify();
                                        }
                                    }
                                    l.frame = Some(frame.clone());
                                }
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
        }
        if let Some(l) = live {
            row = row
                .children(self.completion_bar(cx))
                .children(self.symbol_bar(cx));
            if let Some(issue) = l.formula_warning() {
                row = row.child(
                    div()
                        .text_xs()
                        .text_color(ink::danger())
                        .child(format!("LaTeX · {issue}")),
                );
            }
            for b in &l.preview {
                if !b.maths.is_empty()
                    || !b.images.is_empty()
                    || (part.is_none() && !b.fields.is_empty())
                {
                    let mut preview =
                        self.preview_block(b, i, self.range().start + b.source.start, cx);
                    if part.is_none() && !b.fields.is_empty() {
                        let start = self.range().start + b.source.start;
                        preview =
                            preview.cursor_pointer().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.finish(cx);
                                    if let Some(n) = s.blocks.iter().position(|b| {
                                        b.source.contains(&start) && !b.fields.is_empty()
                                    }) {
                                        s.edit(n, false, w, cx);
                                    }
                                }),
                            );
                    }
                    row = row.child(preview);
                }
            }
        }
        if let Some(l) = live.filter(|_| lang.is_some() && self.blocks[i].code) {
            return div()
                .w_full()
                .bg(ink::code())
                .rounded_md()
                .child(self.code_header(l.text(), i, cx))
                .child(row);
        }
        row
    }
}
