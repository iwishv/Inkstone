use super::*;
use regex::{NoExpand, Regex, RegexBuilder};

pub(crate) struct Tools {
    pub writing: super::writing::Writing,
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    pub open: bool,
    replace: bool,
    regex: bool,
    case_sensitive: bool,
    hits: Vec<Range<usize>>,
    current: usize,
    invalid: bool,
    pub outline: bool,
    section: Option<usize>,
    pub(crate) jump: Option<usize>,
    pub anchor: Option<Point<Pixels>>,
}

pub(crate) fn pattern(q: &str, regex: bool, case: bool) -> Result<Regex, regex::Error> {
    let p = if regex {
        q.to_owned()
    } else {
        regex::escape(q)
    };
    RegexBuilder::new(&p)
        .case_insensitive(!case)
        .multi_line(true)
        .build()
}

impl Tools {
    pub fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("查找 Markdown")));
        let replacement =
            cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("替换为")));
        cx.subscribe_in(&query, w, |s, _, ev: &InputEvent, _, cx| {
            if !s.tools.open {
                return;
            }
            match ev {
                InputEvent::Change => s.search(0, cx),
                InputEvent::PressEnter { .. } => s.step_match(false, cx),
                _ => {}
            }
        })
        .detach();
        cx.subscribe_in(&replacement, w, |s, _, ev: &InputEvent, w, cx| {
            if s.tools.open && matches!(ev, InputEvent::PressEnter { .. }) {
                s.replace_hit(false, w, cx);
            }
        })
        .detach();
        Self {
            query,
            replacement,
            open: false,
            replace: false,
            regex: false,
            case_sensitive: false,
            hits: vec![],
            current: 0,
            invalid: false,
            outline: false,
            section: None,
            jump: None,
            anchor: None,
            writing: Default::default(),
        }
    }
    pub fn close(&mut self) {
        self.open = false;
        self.hits.clear();
        self.jump = None;
        self.anchor = None;
    }
    fn pattern(&self, cx: &App) -> Option<Result<Regex, regex::Error>> {
        let q = self.query.read(cx).value();
        (!q.is_empty()).then(|| pattern(&q, self.regex, self.case_sensitive))
    }
}

impl Editor {
    pub(crate) fn locate(
        &mut self,
        query: String,
        regex: bool,
        case: bool,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish(cx);
        self.tools.regex = regex;
        self.tools.case_sensitive = case;
        self.tools.open = true;
        self.tools.replace = false;
        self.tools
            .query
            .update(cx, |v, cx| v.set_value(query, w, cx));
        cx.defer_in(w, move |s, _, cx| {
            if s.tools.open {
                s.search(at, cx)
            }
        });
        w.focus(&self.focus);
    }
    pub(crate) fn show_search(&mut self, replace: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let seed = self
            .selection_range()
            .filter(|r| !r.is_empty() && r.len() < 256)
            .map(|r| self.snapshot(cx)[r].to_owned());
        self.finish(cx);
        self.naming = None;
        self.tools.open = true;
        self.tools.replace = replace;
        self.tools.query.update(cx, |q, cx| {
            if let Some(seed) = seed.filter(|t| !t.contains('\n')) {
                q.set_value(
                    if self.tools.regex {
                        regex::escape(&seed)
                    } else {
                        seed
                    },
                    w,
                    cx,
                );
            }
            q.focus(w, cx);
        });
        self.search(0, cx);
    }

    fn search(&mut self, from: usize, cx: &mut Context<Self>) {
        let p = self.tools.pattern(cx);
        self.tools.invalid = matches!(p, Some(Err(_)));
        self.tools.hits = match p {
            Some(Ok(re)) => re.find_iter(&self.doc).map(|m| m.range()).collect(),
            _ => vec![],
        };
        let n = self.tools.hits.partition_point(|r| r.start < from);
        self.tools.current = if n == self.tools.hits.len() { 0 } else { n };
        self.reveal(cx);
    }
    fn reveal(&mut self, cx: &mut Context<Self>) {
        self.tools.jump = self.tools.hits.get(self.tools.current).map(|r| {
            self.blocks
                .partition_point(|b| b.source.end <= r.start)
                .min(self.blocks.len().saturating_sub(1))
        });
        self.follow = false;
        cx.notify();
    }
    pub(crate) fn step_match(&mut self, back: bool, cx: &mut Context<Self>) {
        let n = self.tools.hits.len();
        if n > 0 {
            self.tools.current = (self.tools.current + if back { n - 1 } else { 1 }) % n;
            self.reveal(cx);
        }
    }
    fn replace_hit(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.tools.hits.get(self.tools.current).cloned() else {
            return;
        };
        let Some(Ok(re)) = self.tools.pattern(cx) else {
            return;
        };
        let value = self.tools.replacement.read(cx).value();
        let mut next = self.doc.clone();
        let from = if all {
            next = if self.tools.regex {
                re.replace_all(&self.doc, value.as_str())
            } else {
                re.replace_all(&self.doc, NoExpand(&value))
            }
            .into_owned();
            0
        } else {
            let mut insert = String::new();
            if self.tools.regex {
                let Some(c) = re.captures_at(&self.doc, r.start) else {
                    return;
                };
                c.expand(&value, &mut insert);
            } else {
                insert.push_str(&value);
            }
            next.replace_range(r.clone(), &insert);
            r.start + insert.len() + usize::from(r.is_empty())
        };
        self.history.observe(&self.doc, &next);
        self.update_document(next);
        self.track_changes(self.doc != self.saved, cx);
        self.message = format!("已替换 {} 处", if all { self.tools.hits.len() } else { 1 });
        self.search(from, cx);
        self.tools.query.update(cx, |q, cx| q.focus(w, cx));
    }

    pub(crate) fn search_bar(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.tools;
        let count = if t.invalid {
            "正则有误".into()
        } else {
            format!(
                "{} / {}",
                if t.hits.is_empty() { 0 } else { t.current + 1 },
                t.hits.len()
            )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_2()
            .bg(ink::sidebar())
            .text_sm()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&t.query)))
                    .child(toggle_button("Aa", t.case_sensitive).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.tools.case_sensitive ^= true;
                            s.search(0, cx);
                        },
                    )))
                    .child(
                        toggle_button(".*", t.regex).on_click(cx.listener(|s, _, _, cx| {
                            s.tools.regex ^= true;
                            s.search(0, cx);
                        })),
                    )
                    .child(count)
                    .child(
                        button("目录")
                            .on_click(cx.listener(|s, _, w, cx| s.show_library(false, w, cx))),
                    )
                    .child(button("↑").on_click(cx.listener(|s, _, _, cx| s.step_match(true, cx))))
                    .child(button("↓").on_click(cx.listener(|s, _, _, cx| s.step_match(false, cx))))
                    .child(
                        toggle_button("替换", t.replace).on_click(cx.listener(|s, _, _, cx| {
                            s.tools.replace ^= true;
                            cx.notify();
                        })),
                    )
                    .child(button("关闭").on_click(cx.listener(|s, _, w, cx| {
                        s.tools.close();
                        w.focus(&s.focus);
                        cx.notify();
                    }))),
            )
            .when(t.replace, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().child(Input::new(&t.replacement)))
                        .child(
                            button("替换当前")
                                .on_click(cx.listener(|s, _, w, cx| s.replace_hit(false, w, cx))),
                        )
                        .child(
                            button("全部替换")
                                .on_click(cx.listener(|s, _, w, cx| s.replace_hit(true, w, cx))),
                        ),
                )
            })
    }

    pub(crate) fn search_block(&self, i: usize, cx: &mut Context<Self>) -> Option<Div> {
        let t = &self.tools;
        if !t.open {
            return None;
        }
        let r = self.blocks[i].source.clone();
        let first = t
            .hits
            .partition_point(|h| h.end <= r.start && h.start < r.start);
        let marks = t
            .hits
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, h)| h.start < r.end)
            .map(|(n, h)| {
                (
                    h.start.saturating_sub(r.start)..h.end.min(r.end) - r.start,
                    HighlightStyle {
                        background_color: Some(
                            (if n == t.current {
                                ink::hit()
                            } else {
                                ink::match_bg()
                            })
                            .into(),
                        ),
                        ..Default::default()
                    },
                )
            })
            .collect::<Vec<_>>();
        if marks.is_empty() {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex_shrink_0()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(ink::search())
                .child(StyledText::new(self.doc[r].to_owned()).with_highlights(marks))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, w, cx| s.edit(i, false, w, cx)),
                ),
        )
    }

    pub(crate) fn show_outline(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if on {
            self.show_reference(false, w, cx);
            return;
        }
        self.visible = true;
        self.tabs.recent_view = false;
        if self.naming.take().is_some() {
            w.focus(&self.focus);
        }
        cx.notify();
    }
    pub(crate) fn side_tabs(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap_1()
            .items_center()
            .flex_shrink_0()
            .pb_1()
            .border_b_1()
            .border_color(ink::line())
            .child(
                icons::tool("notes", "文件", !self.tabs.recent_view)
                    .on_click(cx.listener(|s, _, w, cx| s.show_outline(false, w, cx))),
            )
            .child(
                icons::tool("recent", "最近", self.tabs.recent_view)
                    .on_click(cx.listener(|s, _, w, cx| s.show_recent(w, cx))),
            )
            .child(div().flex_1())
            .child(
                icons::tool("open-dir", "打开目录", false)
                    .on_click(cx.listener(|s, _, w, cx| s.folder(&Folder, w, cx))),
            )
    }
    pub(crate) fn outline_view(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = div().id("outline").flex_1().min_h_0().overflow_y_scroll();
        // A live paragraph can change its heading level while typing. Avoid
        // reparsing the entire manuscript on every scroll or caret repaint.
        let live = self.live.as_ref().filter(|l| l.part.is_none());
        let fresh = (self.raw
            || live.is_some_and(|l| l.text().contains('\n'))
            || (self.active.is_some() && self.live.is_none()))
        .then(|| blocks(&self.snapshot(cx)));
        let edited = live.filter(|_| fresh.is_none()).map(|l| blocks(l.text()));
        let mut empty = true;
        for (i, b) in fresh
            .as_ref()
            .unwrap_or(&self.blocks)
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let updated = edited
                    .as_ref()
                    .filter(|_| self.active == Some(i))
                    .and_then(|v| v.first());
                (i, updated.unwrap_or(b))
            })
            .filter(|(_, b)| b.heading > 0)
        {
            empty = false;
            let label = b.text.trim().to_owned();
            list = list.child(
                div()
                    .id(("section", i))
                    .truncate()
                    .cursor_pointer()
                    .rounded(px(5.))
                    .relative()
                    .py_1()
                    .pr_1()
                    .pl(px(10. + 14. * (b.heading - 1) as f32))
                    .when(b.heading > 1, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(11. + 14. * (b.heading - 2) as f32))
                                .w(px(1.))
                                .bg(ink::line()),
                        )
                    })
                    .when(b.heading >= 3, |d| d.text_color(ink::muted()))
                    .when(b.heading <= 2, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(self.tools.section == Some(i), |d| {
                        d.bg(ink::active()).text_color(ink::accent())
                    })
                    .when(self.tools.section != Some(i), |d| {
                        d.hover(|d| d.bg(ink::hover()).text_color(ink::text()))
                    })
                    .child(if label.is_empty() {
                        "无标题".to_string()
                    } else {
                        label
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.finish(cx);
                        s.tools.jump = Some(i);
                        s.tools.section = Some(i);
                        s.follow = false;
                        w.focus(&s.focus);
                        cx.notify();
                    })),
            );
        }
        list.when(empty, |d| {
            d.child(
                div()
                    .p_2()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("使用 # 标题生成大纲")),
            )
        })
    }
    pub(crate) fn page_layout(
        &mut self,
        items: &[Bounds<Pixels>],
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.media.centers = items.iter().map(|r| r.top() + r.size.height / 2.).collect();
        let top = self.sheet.bounds().top();
        if self.layout_cache.pane_height != self.sheet.bounds().size.height {
            self.layout_cache.pane_height = self.sheet.bounds().size.height;
            cx.notify();
        }
        let rows = self.layout_cache.rows();
        let y = -f32::from(self.sheet.offset().y) - self.layout_cache.pad();
        let delta = self.layout_cache.measure(&rows, items, y);
        if let Some(i) = self.tools.jump.take()
            && let Some(item) = rows.binary_search(&i).ok().and_then(|j| items.get(j))
        {
            self.sheet
                .set_offset(self.sheet.offset() + point(px(0.), top + px(16.) - item.top()));
            cx.notify();
            return;
        }
        // At the bottom GPUI has already aligned the newly measured page.
        // Applying the top paragraph correction here would undo that alignment.
        if delta.abs() > 0.25 && !self.layout_cache.anchor_bottom {
            if let Some((prior, goal)) = &mut self.smooth {
                *prior -= px(delta);
                *goal -= px(delta);
            }
            self.sheet
                .set_offset(self.sheet.offset() - point(px(0.), px(delta)));
        }
        let anchored_y = if self.layout_cache.anchor_bottom {
            y
        } else {
            y + delta
        };
        if delta.abs() > 0.25 || self.layout_cache.needs_refresh(anchored_y) {
            cx.notify();
        }
        if self.tools.outline && !self.raw {
            let at = self.layout_cache.index(anchored_y + 48.);
            let current = self.blocks[..=at].iter().rposition(|b| b.heading > 0);
            if self.tools.section != current {
                self.tools.section = current;
                cx.notify();
            }
        }
    }

    pub(crate) fn selection_range(&self) -> Option<Range<usize>> {
        if let Some(r) = self.selected_doc() {
            return Some(r);
        }
        let r = self.live.as_ref()?.selection();
        let start = self.range().start;
        Some(start + r.start..start + r.end)
    }
    pub(crate) fn format_selection(&mut self, mark: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(w)
            || self.tools.open
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return;
        }
        let Some(r) = self.selection_range() else {
            return;
        };
        let text = self.snapshot(cx);
        if self.multi.ranges.len() > 1 {
            if self.multi.original != text || self.multi.ranges[0] != r {
                return;
            }
            let mut ranges = self.multi.ranges.clone();
            ranges.sort_by_key(|r| r.start);
            let mut next = String::new();
            let mut prev = 0;
            let mut caret = 0;
            for range in ranges {
                if range.is_empty() || text[range.clone()].contains('\n') {
                    return;
                }
                let (span, value, _) = formatted(&text, range, mark);
                if span.start < prev {
                    self.message = "格式范围重叠，未修改".into();
                    cx.notify();
                    return;
                }
                next.push_str(&text[prev..span.start]);
                next.push_str(&value);
                if prev == 0 {
                    caret = next.len();
                }
                prev = span.end;
            }
            next.push_str(&text[prev..]);
            self.history.observe(&text, &next);
            self.restore_doc(next, caret, w, cx);
            return;
        }
        if text[r.clone()].contains('\n') {
            if mark == "$" {
                self.message = "行内公式需要单行选区".into();
                cx.notify();
                return;
            }
            let next = format_lines(&text[r.clone()], mark);
            if next != text[r.clone()] {
                self.splice_doc(r, &next, w, cx);
            }
            return;
        }
        if self.span.is_none()
            && let Some(l) = &mut self.live
        {
            let (replace, value, sel) = formatted(l.text(), l.selection(), mark);
            l.apply_format(replace, &value, sel);
            self.changed(cx);
        } else {
            let (replace, value, _) = formatted(&text, r, mark);
            self.splice_doc(replace, &value, w, cx);
        }
    }
    fn toolbar_format(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.raw
            && self.multi.ranges.len() <= 1
            && self.selection_range().is_some_and(|r| !r.is_empty())
            && let Some(key) = settings::shortcuts::KEYS.iter().find(|k| k.id == id)
        {
            self.run_format(key, w, cx);
        }
    }
    pub(crate) fn toolbar(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let l = self.live.as_ref()?;
        if !self.settings.values.toolbar
            || self.tools.open
            || l.drag
            || l.marked.is_some()
            || self.selection_range()?.is_empty()
            || !self.focus.is_focused(w)
        {
            return None;
        }
        let anchor = self.tools.anchor?;
        let multi = self.span.is_some() || l.text()[l.selection()].contains('\n');
        let bounds = self.sheet.bounds();
        if anchor.y < bounds.top() || anchor.y > bounds.bottom() {
            return None;
        }
        let multiple = self.multi.ranges.len() > 1;
        let compact = bounds.size.width < px(460.);
        let x = (anchor.x - px(90.))
            .min(bounds.right() - px(if compact { 325. } else { 410. }))
            .max(bounds.left() + px(6.));
        let bar_height = px(if compact { 122. } else { 84. });
        let y = if anchor.y < bounds.top() + bar_height {
            anchor.y + px(44.)
        } else {
            anchor.y - bar_height
        };
        let mut bar = div()
            .absolute()
            .left(x)
            .top(y.min(bounds.bottom() - bar_height).max(bounds.top()))
            .max_w((bounds.size.width - px(12.)).max(px(50.)))
            .flex()
            .flex_wrap()
            .gap_1()
            .p_1()
            .rounded_lg()
            .shadow_md()
            .bg(rgb(0x183c34))
            .occlude();
        if multiple {
            bar = bar.child(
                div()
                    .text_xs()
                    .py_1()
                    .text_color(rgb(0xf2f9f6))
                    .child(format!("×{}", self.multi.ranges.len())),
            );
        }
        for (name, mark) in [
            ("B", "**"),
            ("I", "*"),
            ("S", "~~"),
            ("</>", "`"),
            ("公式", "$"),
            ("链接", "["),
        ] {
            if multi && mark == "$" {
                continue;
            }
            bar = bar.child(
                button_base(name)
                    .px(px(if compact { 3. } else { 6. }))
                    .bg(rgb(0x183c34))
                    .text_color(rgb(0xf2f9f6))
                    .hover(|d| d.bg(rgb(0x386256)))
                    .when(name == "B", |d| d.font_weight(FontWeight::BOLD))
                    .when(name == "I", |d| d.italic())
                    .when(name == "S", |d| d.line_through())
                    .on_click(cx.listener(move |s, _, w, cx| s.format_selection(mark, w, cx))),
            );
        }
        for (i, name) in ["红", "蓝", "绿", "紫"].into_iter().enumerate() {
            let mark = document::inline::COLORS[i];
            let tint = document::inline::DARK_COLORS[i];
            let hint = if crate::locale::is_english() {
                ["Red", "Blue", "Green", "Purple"][i].to_owned() + " · click again to clear"
            } else {
                format!("{name}色 · 再次点击取消")
            };
            bar = bar.child(
                button_base(if crate::locale::is_english() {
                    ["R", "B", "G", "P"][i]
                } else {
                    name
                })
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                })
                .px_1()
                .bg(rgb(0x183c34))
                .text_color(rgb(tint))
                .hover(|d| d.bg(rgb(0x386256)))
                .on_click(cx.listener(move |s, _, w, cx| s.format_selection(mark, w, cx))),
            );
        }
        if multiple {
            return Some(bar);
        }
        if !l.cell && l.part.is_none() {
            let mut row = div()
                .flex()
                .flex_wrap()
                .gap_1()
                .w_full()
                .border_t_1()
                .border_color(rgb(0x386256))
                .pt_1();
            for (id, label) in [
                ("paragraph", "¶"),
                ("h1", "H1"),
                ("h2", "H2"),
                ("h3", "H3"),
                ("quote", "❝"),
                ("bullets", "• ≡"),
                ("numbers", "1."),
                ("task", "☑"),
            ] {
                let k = settings::shortcuts::KEYS
                    .iter()
                    .find(|k| k.id == id)
                    .unwrap();
                let hint = format!(
                    "{} · {}",
                    crate::locale::tr(k.label),
                    settings::shortcuts::display(k.key(&self.settings.values))
                );
                row = row.child(
                    button_base(label)
                        .px_2()
                        .text_color(rgb(0xf2f9f6))
                        .hover(|d| d.bg(rgb(0x386256)))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                        })
                        .on_click(cx.listener(move |s, _, w, cx| s.toolbar_format(id, w, cx))),
                );
            }
            bar = bar.child(
                button_base("AI")
                    .px_2()
                    .text_color(rgb(0xf2f9f6))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_ai(true, true, w, cx))),
            );
            return Some(bar.w(px(if compact { 325. } else { 410. })).child(row));
        }
        Some(
            bar.child(
                button_base("AI")
                    .px_2()
                    .text_color(rgb(0xf2f9f6))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_ai(true, true, w, cx))),
            ),
        )
    }
}
fn toggle_button(label: &'static str, on: bool) -> Stateful<Div> {
    if !on {
        return button(label);
    }
    button_base(label)
        .bg(ink::active())
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|d| d.bg(ink::hover()))
}

fn format_lines(text: &str, mark: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let start = settings::shortcuts::prefix_range(line).end;
        let end = line.trim_end().len();
        if start >= end {
            out.push_str(line);
            continue;
        }
        let (_, value, _) = formatted(line, start..end, mark);
        out.push_str(&line[..start]);
        out.push_str(&value);
        out.push_str(&line[end..]);
    }
    out
}

fn formatted(text: &str, r: Range<usize>, mark: &str) -> (Range<usize>, String, Range<usize>) {
    let body = &text[r.clone()];
    let start = r.start;
    if document::inline::COLORS.contains(&mark) {
        let end = "</span>";
        let mut replace = r.clone();
        let mut content = body;
        for color in document::inline::COLORS {
            let tag = document::inline::color_tag(color);
            if text[..start].ends_with(&tag) && text[r.end..].starts_with(end) {
                replace = start - tag.len()..r.end + end.len();
            } else if let Some(inner) = body.strip_prefix(&tag).and_then(|s| s.strip_suffix(end)) {
                content = inner;
            } else {
                continue;
            }
            if color == mark {
                let pos = replace.start;
                return (replace, content.into(), pos..pos + content.len());
            }
            break;
        }
        let tag = document::inline::color_tag(mark);
        let pos = replace.start + tag.len();
        return (
            replace,
            format!("{tag}{content}{end}"),
            pos..pos + content.len(),
        );
    }
    if mark == "[" {
        let label = if body.is_empty() {
            "链接文字"
        } else {
            body
        };
        let url = start + label.len() + 3;
        return (r, format!("[{label}](https://)"), url..url + 8);
    }
    let n = mark.len();
    let surrounds = |left: &str, right: &str| {
        left.ends_with(mark)
            && right.starts_with(mark)
            && (mark != "*" || !left.ends_with("**") || left.ends_with("***"))
    };
    if surrounds(&text[..start], &text[r.end..]) {
        return (start - n..r.end + n, body.into(), start - n..r.end - n);
    }
    if body.len() >= 2 * n
        && body.starts_with(mark)
        && body.ends_with(mark)
        && !(mark == "*" && body.starts_with("**"))
    {
        let inner = &body[n..body.len() - n];
        return (r, inner.into(), start..start + inner.len());
    }
    let sel = start + n..r.end + n;
    (r, format!("{mark}{body}{mark}"), sel)
}

#[cfg(test)]
mod tests {
    use super::{formatted, pattern};
    #[test]
    fn purple_selection_roundtrip() {
        let s = "e\u{301}🌱";
        let (_, marked, r) = formatted(s, 0..s.len(), "#8750bc");
        assert_eq!(formatted(&marked, r, "#8750bc").1, s);
        let (_, v, sel) = formatted("文🌱", 0..7, "#8750bc");
        assert_eq!(v, "<span style=\"color:#8750bc\">文🌱</span>");
        assert_eq!(formatted(&v, sel, "#8750bc").1, "文🌱");
    }
    #[test]
    fn color_toggle_and_projection() {
        let (.., value, sel) = formatted("标题", 0..6, "#d64b48");
        assert_eq!(value, "<span style=\"color:#d64b48\">标题</span>");
        assert_eq!(formatted(&value, sel, "#d64b48").1, "标题");
        let doc = crate::document::blocks(&value);
        assert_eq!(doc[0].inline.as_ref().unwrap().text, "标题");
        let mixed = formatted(&format!("前{value}后"), 0..value.len() + 6, "#2572cf").1;
        let p = crate::document::inline::project(&mixed, None, 0..0, None);
        let red = doc[0].inline.as_ref().unwrap().runs[0].1;
        assert_eq!(p.runs[1].1, red);
    }
    #[test]
    fn format_chinese_and_unicode() {
        let (_, value, sel) = formatted("🌱甲", 4..7, "**");
        assert_eq!(value, "**甲**");
        assert_eq!(formatted("🌱**甲**", sel, "**"), (4..11, "甲".into(), 4..7));
        let (_, link, url) = formatted("甲", 0..3, "[");
        assert_eq!(&link[url], "https://");
        assert_eq!(formatted("甲", 3..3, "*").2, 4..4);
    }
    #[test]
    fn multiline_keeps_prefixes() {
        let s = "# 标题\r\n\r\n- [ ] 待办  \r\n正文";
        let a = super::format_lines(s, "**");
        assert_eq!(a, "# **标题**\r\n\r\n- [ ] **待办**  \r\n**正文**");
        assert_eq!(super::format_lines(&a, "**"), s);
    }
    #[test]
    fn literal_and_regex() {
        assert_eq!(
            pattern("a.", false, false)
                .unwrap()
                .find_iter("a. A. aa")
                .count(),
            2
        );
        assert!(pattern("[", true, true).is_err());
        assert_eq!(
            pattern("第([0-9]+)章", true, true)
                .unwrap()
                .replace_all("第12章", "章$1"),
            "章12"
        );
    }
}

#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = format!("甲乙\n\n{}## 第二节\n\n甲乙", "示例段落\n\n".repeat(32));
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for (i, key) in [
                "shift-right",
                "cmd-b",
                "cmd-b",
                "cmd-i",
                "cmd-z",
                "cmd-shift-l",
                "cmd-alt-f",
                "",
                "cmd-g",
                "",
                "escape",
                "cmd-z",
                "alt-cmd-k",
                "",
                "",
                "",
                "cmd-z",
                "cmd-shift-z",
            ]
            .iter()
            .enumerate()
            {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(320))
                    .await;
                cx.update(|w, cx| {
                    eprintln!("step {i}: {key}");
                    if i == 1 {
                        assert!(editor.read(cx).tools.anchor.is_some());
                    }
                    if !key.is_empty() {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| match i {
                        0 => assert_eq!(s.selection_range(), Some(0..3)),
                        1 => {
                            assert!(s.snapshot(cx).starts_with("**甲**乙"));
                        }
                        2 | 4 => assert_eq!(s.snapshot(cx), s.saved),
                        3 => assert!(s.snapshot(cx).starts_with("*甲*乙")),
                        5 => assert!(s.tools.outline),
                        6 => {
                            assert!(s.tools.open && s.tools.replace);
                            s.tools.query.update(cx, |q, cx| q.set_value("甲", w, cx));
                            s.tools
                                .replacement
                                .update(cx, |q, cx| q.set_value("丙", w, cx));
                        }
                        7 => assert_eq!(s.tools.hits.len(), 2),
                        8 => assert_eq!(s.tools.current, 1),
                        9 => {
                            assert!(s.sheet.offset().y < px(-200.));
                            s.replace_hit(true, w, cx);
                            assert_eq!(s.doc.matches("丙").count(), 2);
                        }
                        10 => assert!(!s.tools.open),
                        11 => assert_eq!(s.snapshot(cx), s.saved),
                        12 => assert_eq!(&s.snapshot(cx)[s.selection_range().unwrap()], "https://"),
                        13 => {
                            s.finish(cx);
                            s.update_document("# 甲\n\n段落\n\n# 乙\n\n结尾".into());
                            s.sheet.set_offset(point(px(0.), px(0.)));
                            s.fold(0, cx);
                        }
                        14 => {
                            assert!(s.layout_cache.hidden(1));
                            assert!(!s.layout_cache.hidden(2));
                            s.move_block(0, 3, w, cx);
                            assert_eq!(s.snapshot(cx), "# 乙\n\n结尾\n\n# 甲\n\n段落");
                            s.tools.writing.focus = true;
                            s.tools.writing.typewriter = true;
                            s.follow = true;
                            cx.notify();
                        }
                        15 => {
                            assert!(s.layout_cache.pad() > 32.);
                            assert!(!s.layout_cache.hidden(1));
                            assert!(s.layout_cache.hidden(3));
                            s.tools.writing.focus = false;
                            s.tools.writing.typewriter = false;
                            cx.notify();
                        }
                        16 => {
                            assert_eq!(s.snapshot(cx), "# 甲\n\n段落\n\n# 乙\n\n结尾");
                            assert!(s.tools.writing.folds.contains_key(&0));
                        }
                        17 => {
                            assert_eq!(s.snapshot(cx), "# 乙\n\n结尾\n\n# 甲\n\n段落");
                            assert!(s.tools.writing.folds.contains_key(&2));
                            s.restore_doc("甲\n\n乙\n\n丙".into(), 0, w, cx);
                            s.select_blocks_to(1, w, cx);
                            s.move_block(1, 2, w, cx);
                            assert_eq!(s.snapshot(cx), "丙\n\n甲\n\n乙");
                            s.span = Some((0, 8));
                            s.toolbar_format("h2", w, cx);
                            assert_eq!(s.snapshot(cx), "## 丙\n\n## 甲\n\n乙");
                            s.travel_edits(false, 2, w, cx);
                            assert_eq!(s.snapshot(cx), "甲\n\n乙\n\n丙");
                        }
                        _ => {}
                    })
                })
                .unwrap();
            }
            std::process::exit(0)
        })
        .detach();
}
