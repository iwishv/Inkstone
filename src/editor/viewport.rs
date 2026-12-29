use super::*;
use document::inline::Projection;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

struct CachedText {
    view: Rc<Projection>,
    dark: bool,
    label: SharedString,
    runs: Vec<TextRun>,
}

// Initial heights should approximate wrapped paragraphs before their first
// layout. Use half-em units for Latin text and full em for CJK. The actual
// measurement always supersedes this estimate, including for mixed fonts.
fn estimated_lines(text: &str, width: f32, size: f32) -> usize {
    let columns = (width / size).floor().max(1.) as usize;
    if text.len() <= columns && !text.contains('\n') {
        return 1;
    }
    text.split('\n')
        .map(|line| {
            if line.is_ascii() {
                return line.len().div_ceil(columns * 2).max(1);
            }
            let units: usize = line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            units.div_ceil(columns * 2).max(1)
        })
        .sum()
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) enum Reading {
    End,
    Paragraph(usize, f32),
}

// Prefix sums include the inter-block gap. Until a row is measured use a
// conservative estimate; only changed measurements invalidate the suffix.
#[derive(Default)]
pub(crate) struct Layout {
    pub range: Range<usize>,
    key: Option<(Pixels, settings::Values, bool)>,
    heights: Vec<f32>,
    hidden: Vec<bool>,
    shown: Vec<usize>,
    pad: f32,
    viewport_height: f32,
    pub(crate) pane_height: Pixels,
    pub(crate) resume: Option<Reading>,
    pub(crate) anchor_bottom: bool,
    starts: Vec<f32>,
    gap: f32,
    text: RefCell<HashMap<usize, CachedText>>,
}
impl Layout {
    pub(crate) fn hidden(&self, i: usize) -> bool {
        self.hidden.get(i).copied().unwrap_or(false)
    }
    pub(crate) fn rows(&self) -> Vec<usize> {
        if self.hidden.is_empty() {
            return self.range.clone().collect();
        }
        let a = self.shown.partition_point(|i| *i < self.range.start);
        let b = self.shown.partition_point(|i| *i < self.range.end);
        self.shown[a..b].to_vec()
    }
    pub(crate) fn pad(&self) -> f32 {
        self.pad
    }
    pub(crate) fn invalidate_from(&mut self, first: usize) {
        self.range = 0..0;
        self.heights.truncate(first);
        self.starts.truncate(first + 1);
        self.text.get_mut().retain(|&i, _| i < first);
    }
    pub fn styled(
        &self,
        i: usize,
        view: &Rc<Projection>,
        build: impl FnOnce() -> (SharedString, Vec<TextRun>),
    ) -> StyledText {
        let mut cache = self.text.borrow_mut();
        if let Some(entry) = cache.get(&i) {
            return StyledText::new(entry.label.clone()).with_runs(entry.runs.clone());
        }
        let (label, runs) = build();
        let bytes = |label: &SharedString, runs: &Vec<TextRun>| {
            label.len() + runs.capacity() * std::mem::size_of::<TextRun>()
        };
        let used = cache
            .values()
            .map(|e| bytes(&e.label, &e.runs))
            .sum::<usize>();
        if used + bytes(&label, &runs) <= super::cache::LAYOUT {
            cache.insert(
                i,
                CachedText {
                    view: view.clone(),
                    dark: ink::dark(),
                    label: label.clone(),
                    runs: runs.clone(),
                },
            );
        }
        StyledText::new(label).with_runs(runs)
    }
    // Fenwick tree: each node ends at i and spans its lowest set bit.
    // A new measurement touches only the ancestors of that row.
    fn start(&self, mut i: usize) -> f32 {
        let mut y = 0.;
        while i > 0 {
            y += self.starts[i];
            i &= i - 1;
        }
        y
    }
    fn rebuild(&mut self, first: usize) {
        for i in first + 1..=self.heights.len() {
            let base = i & (i - 1);
            let mut sum = self.heights[i - 1] + self.gap;
            let mut j = i - 1;
            while j > base {
                sum += self.starts[j];
                j &= j - 1;
            }
            self.starts[i] = sum;
        }
    }
    fn visible(&self, y: f32, h: f32) -> Range<usize> {
        let h = h.max(240.);
        let pad = (h * 0.5).max(180.);
        let start = self.index(y - pad);
        let end = self.index(y + h + pad) + 1;
        start..end
    }
    pub fn index(&self, mut y: f32) -> usize {
        let n = self.heights.len();
        let mut step = n.next_power_of_two();
        let mut i = 0;
        while step > 0 {
            let next = i + step;
            if next <= n && self.starts[next] <= y {
                y -= self.starts[next];
                i = next;
            }
            step >>= 1;
        }
        i.min(self.shown.last().copied().unwrap_or(n.saturating_sub(1)))
    }
    pub fn spacer(&self, r: Range<usize>) -> Div {
        div().flex_shrink_0().w_full().h(px(
            (self.start(r.end) - self.start(r.start) - self.gap).max(0.)
        ))
    }
    pub fn measure(&mut self, rows: &[usize], items: &[Bounds<Pixels>], y: f32) -> f32 {
        let anchor = self.index(y);
        let before = self.start(anchor);
        for (i, item) in rows.iter().copied().zip(items) {
            let height = f32::from(item.size.height);
            let delta = height - self.heights[i];
            if delta.abs() > 0.25 {
                self.heights[i] = height;
                let mut j = i + 1;
                while j < self.starts.len() {
                    self.starts[j] += delta;
                    j += j & j.wrapping_neg();
                }
            }
        }
        self.start(anchor) - before
    }
    pub fn needs_refresh(&self, y: f32) -> bool {
        !self.covers(y, self.viewport_height)
    }
    // Keep the current mount while there is still a safety margin on both sides.
    fn covers(&self, y: f32, h: f32) -> bool {
        if self.range.is_empty() || self.range.end > self.heights.len() {
            return false;
        }
        let h = h.max(240.);
        let guard = (h * 0.18).max(64.);
        self.range.start <= self.index(y - guard)
            && self.range.end > self.index(y + h + guard)
            && self.range.len() <= self.visible(y, h).len().saturating_mul(2)
    }
}
impl Editor {
    pub(crate) fn reading(&self) -> Option<Reading> {
        let cache = &self.layout_cache;
        if self.raw || cache.heights.is_empty() {
            return cache.resume;
        }
        let scroll = -self.sheet.offset().y;
        if scroll > px(0.) && scroll >= self.sheet.max_offset().height - px(0.5) {
            return Some(Reading::End);
        }
        let y = f32::from(scroll) - cache.pad;
        if y < 0. {
            return None;
        }
        let i = cache.index(y);
        Some(Reading::Paragraph(
            i,
            ((y - cache.start(i)) / cache.heights[i].max(1.)).clamp(0., 1.),
        ))
    }

    pub(crate) fn prepare_layout(&mut self, w: &Window) {
        // The scroll handle still describes the previous frame. Newly mounted
        // paragraphs may wrap taller than their virtual spacers this frame.
        let limit = self.sheet.max_offset().height;
        let offset = self.sheet.offset().y;
        let resume = self
            .layout_cache
            .resume
            .take()
            .filter(|_| !self.follow && self.tools.jump.is_none());
        self.layout_cache.anchor_bottom = matches!(resume, Some(Reading::End))
            || (self.layout_cache.key.is_some()
                && limit > px(0.)
                && offset <= -limit + px(0.5)
                && self.tools.jump.is_none()
                && !self.follow
                && self.smooth.is_none_or(|(_, goal)| goal <= offset));
        if self.layout_cache.anchor_bottom {
            self.sheet.scroll_to_bottom();
        }
        let prefs = &self.settings.values;
        let geometry = self.geometry(w);
        let width = px(geometry.page_width);
        let width = if self.embedded && self.sheet.bounds().size.width > px(0.) {
            self.sheet.bounds().size.width
        } else {
            width
        };
        let width = width.min(px(prefs.width()));
        let n = if self.raw { 1 } else { self.blocks.len() };
        let cache = &mut self.layout_cache;
        let pad = if self.tools.writing.typewriter && !self.raw {
            let pos = prefs.line_position as f32 / 100.;
            (f32::from(w.viewport_size().height) * pos.max(1. - pos)).max(32.)
        } else {
            (f32::from(width) * 0.05).clamp(20., 42.)
        };
        cache.pad = pad;
        let reveal = self.tools.jump.or(self.active);
        let folding = !self.raw && !self.tools.open && !self.tools.writing.folds.is_empty();
        if folding == cache.hidden.is_empty()
            || (folding && (cache.heights.len() != n || reveal.is_some_and(|i| cache.hidden(i))))
        {
            let mask = if !folding {
                vec![]
            } else {
                super::writing::hidden(&self.blocks, &mut self.tools.writing.folds, reveal)
            };
            if mask != cache.hidden {
                cache.shown = mask
                    .iter()
                    .enumerate()
                    .filter_map(|(i, hidden)| (!hidden).then_some(i))
                    .collect();
                cache.hidden = mask;
                cache.invalidate_from(0);
                self.formulas.refresh_visible();
            }
        }
        // Background and theme changes do not affect paragraph measurements.
        if cache.key.as_ref().is_none_or(|(w, values, raw)| {
            *w != width || *raw != self.raw || !values.same_layout(prefs)
        }) {
            cache.invalidate_from(0);
            cache.key = Some((width, prefs.clone(), self.raw));
            cache.gap = 0.;
        }
        if cache.heights.len() != n {
            cache.invalidate_from(n);
            let first = cache.heights.len();
            cache
                .heights
                .extend(self.blocks.iter().take(n).skip(first).map(|b| {
                    if !self.raw
                        && let Some(view) = &b.inline
                    {
                        // Page padding is 32 px and paragraph padding 12 px per side.
                        let lines = estimated_lines(
                            &view.text,
                            f32::from(width) - 88.,
                            prefs.heading(b.heading),
                        );
                        return prefs.height(b.heading) * lines as f32 + 16.;
                    }
                    let lines = if !b.rows.is_empty() {
                        b.rows.len()
                    } else if !b.fields.is_empty() {
                        b.fields.len()
                    } else {
                        1
                    };
                    (prefs.height(b.heading) + 16.) * lines as f32 + 180. * b.images.len() as f32
                }));
            for i in first..n {
                if cache.hidden(i) {
                    cache.heights[i] = 0.;
                } else {
                    cache.heights[i] += if self.raw {
                        prefs.spacing()
                    } else {
                        prefs.block_gap(
                            self.blocks[i].heading,
                            self.blocks.get(i + 1).map_or(0, |next| next.heading),
                        )
                    };
                }
            }
            cache.starts.resize(n + 1, 0.);
            cache.rebuild(first);
        }
        let h = if geometry.split == Some(ui::panels::Edge::Vertical) {
            f32::from(w.viewport_size().height) * geometry.ratio
        } else {
            f32::from(w.viewport_size().height)
        };
        // The refresh check in prepaint must use this same split-pane height.
        cache.viewport_height = h;
        let mut y = -f32::from(self.sheet.offset().y) - pad;
        if let Some(Reading::Paragraph(i, fraction)) = resume
            && i < n
            && !cache.hidden(i)
        {
            y = cache.start(i) + fraction.clamp(0., 1.) * cache.heights[i];
            self.sheet.set_offset(point(px(0.), px(-y - pad)));
        } else if matches!(resume, Some(Reading::End)) {
            y = (cache.start(n) - h + pad).max(0.);
        }
        let mut range = if resume.is_none() && cache.covers(y, h) {
            cache.range.clone()
        } else {
            cache.visible(y, h)
        };
        let target = self
            .tools
            .jump
            .or(if self.follow { self.active } else { None });
        if let Some(i) = target.filter(|i| *i < n && !range.contains(i)) {
            y = cache.start(i).min((cache.start(n) - h).max(0.));
            self.sheet.set_offset(point(px(0.), px(-y - pad + 16.)));
            range = cache.visible(y, h);
        }
        if cache.range != range {
            cache.range = range;
            self.formulas.refresh_visible();
        }
        // Retain at most 24 extra text layouts for short reverse scrolls.
        // Discard stale content and theme mismatches even inside the margin.
        cache.text.get_mut().retain(|&i, entry| {
            cache.range.start.saturating_sub(12) <= i
                && i < cache.range.end.saturating_add(12)
                && i < self.blocks.len()
                && entry.dark == ink::dark()
                && self.blocks[i]
                    .inline
                    .as_ref()
                    .is_some_and(|v| Rc::ptr_eq(v, &entry.view))
        });
    }
}
#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = format!(
            "{}$$x\\label{{far}}$$\n\n末尾",
            "测试 **文本**\n\n".repeat(1000)
        );
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            let mut before = px(0.);
            let mut paragraph = 0;
            for step in 0..10 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(650))
                    .await;
                cx.update(|w, cx| {
                    if step == 7 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-right").unwrap(), cx);
                        return;
                    }
                    if step == 8 {
                        before = editor.read(cx).sheet.offset().y;
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                        return;
                    }
                    editor.update(cx, |s, cx| {
                        let rows = s.layout_cache.range.clone();
                        eprintln!("viewport {step} {rows:?} scroll={:?}", s.sheet.offset().y);
                        assert!(rows.len() < 50);
                        match step {
                            0 => {
                                assert!(s.timing.summary().is_some());
                                eprintln!("正文预绘制平均和 P95 毫秒: {:?}", s.timing.summary());
                                assert!(
                                    rows.contains(&0) && s.formulas.names().any(|n| n == "far")
                                );
                                assert!(!s.busy && s.math_cache.is_empty());
                                s.sheet.set_offset(point(px(0.), px(-29000.)));
                            }
                            1 => {
                                assert!(rows.contains(&500));
                                assert_eq!(s.active, Some(0));
                                s.tools.jump = Some(1000);
                            }
                            2 => {
                                assert!(rows.contains(&1000));
                                s.tools.jump = Some(0);
                            }
                            3 => {
                                assert!(rows.contains(&0));
                                s.replace_text_in_range(None, "追加", w, cx);
                                s.finish(cx);
                            }
                            4 => {
                                assert_eq!(s.doc, format!("追加{}", s.saved));
                                assert!(s.timing.local > 0);
                                s.doc = format!(
                                    "{}{}",
                                    "论文段落".repeat(1400),
                                    "\n\n正文内容".repeat(180)
                                );
                                s.saved = s.doc.clone();
                                s.blocks = blocks(&s.doc);
                                s.sheet.set_offset(point(px(0.), px(0.)));
                            }
                            5 => {
                                s.sheet
                                    .set_offset(point(px(0.), -px(s.layout_cache.start(90))));
                            }
                            6 => {
                                paragraph =
                                    s.layout_cache.index(f32::from(-s.sheet.offset().y) + 180.);
                                s.edit(paragraph, false, w, cx);
                            }
                            _ => {
                                eprintln!(
                                    "Enter: {paragraph} -> {:?}, focused={}, before={before:?}",
                                    s.active,
                                    s.focus.is_focused(w)
                                );
                                assert!(s.focus.is_focused(w));
                                assert_eq!(s.active, Some(paragraph + 1));
                                assert!((s.sheet.offset().y - before).abs() < px(100.));
                                s.replace_text_in_range(None, "新增正文", w, cx);
                                assert!(
                                    s.snapshot(cx).contains("正文内容\n\n新增正文\n\n正文内容")
                                );
                            }
                        }
                        cx.notify();
                    })
                })
                .unwrap();
            }
            std::process::exit(0);
        })
        .detach();
}
#[cfg(test)]
mod tests {
    use super::{Bounds, Layout, point, px, size};
    #[test]
    fn estimates_wrapped_and_empty_lines() {
        assert_eq!(super::estimated_lines("中文中文", 80., 20.), 1);
        assert_eq!(super::estimated_lines("中文中文中", 80., 20.), 2);
        assert_eq!(super::estimated_lines("12345678", 80., 20.), 1);
        assert_eq!(super::estimated_lines("中\n\n文", 80., 20.), 3);
        assert_eq!(super::estimated_lines("", 0., 20.), 1);
    }
    #[test]
    fn split_view_refresh_uses_pane_height() {
        let mut c = Layout {
            heights: vec![50.; 100],
            starts: vec![0.; 101],
            viewport_height: 400.,
            ..Default::default()
        };
        c.rebuild(0);
        c.range = c.visible(1000., 400.);
        assert!(!c.needs_refresh(1000.));
        assert!(
            !c.needs_refresh(1060.),
            "small scroll stays within overscan"
        );
        assert!(c.needs_refresh(1500.));
    }
    #[test]
    fn collapsed_tail_does_not_mount_hidden_rows() {
        let mut c = Layout {
            heights: vec![50., 0., 0., 50., 0.],
            starts: vec![0.; 6],
            hidden: vec![false, true, true, false, true],
            shown: vec![0, 3],
            range: 0..5,
            ..Default::default()
        };
        c.rebuild(0);
        assert_eq!(c.index(500.), 3);
        assert_eq!(c.rows(), vec![0, 3]);
    }
    #[test]
    #[ignore = "manual timings; run with --ignored --nocapture"]
    fn long_document_benchmark() {
        use crate::editor::{blocks, editing::pattern, history::History};
        use std::time::Instant;
        let doc = "论文 **段落** 中文与 emoji 😀 以及长文本查找\n\n".repeat(5000);
        let t = Instant::now();
        let parsed = blocks(&doc);
        let open = t.elapsed();
        let span = parsed[2500].source.clone();
        let id = std::rc::Rc::new(());
        let mut h = History::default();
        let t = Instant::now();
        h.observe_live(&doc, span.clone(), "测试", &id);
        let first = t.elapsed();
        let t = Instant::now();
        for n in 0..200 {
            h.observe_live(&doc, span.clone(), &format!("连续输入{n}"), &id);
        }
        let edits = t.elapsed();
        let mut layout = Layout {
            heights: vec![46.; parsed.len()],
            starts: vec![0.; parsed.len() + 1],
            gap: 12.,
            ..Default::default()
        };
        layout.rebuild(0);
        let t = Instant::now();
        for i in 0..5000 {
            std::hint::black_box(layout.visible(i as f32 * 58., 800.));
        }
        let scroll = t.elapsed();
        let t = Instant::now();
        assert_eq!(
            pattern("长文本", false, true)
                .unwrap()
                .find_iter(&doc)
                .count(),
            5000
        );
        eprintln!(
            "10k lines: parse={open:?} first_history={first:?} history_200={edits:?} visible_5000={scroll:?} search={:?}",
            t.elapsed()
        );
    }
    #[test]
    fn performance_anchor_after_many_height_changes() {
        let mut c = Layout {
            heights: vec![40.; 10000],
            starts: vec![0.; 10001],
            ..Default::default()
        };
        c.rebuild(0);
        let mut y = 200000.;
        for i in 0..1000 {
            let row = if i % 2 == 0 { i } else { i + 5000 };
            let delta = c.measure(
                &[row],
                &[Bounds::new(point(px(0.), px(0.)), size(px(100.), px(51.)))],
                y,
            );
            y += delta;
            assert_eq!(c.index(y), 5000);
        }
        assert_eq!(y, 205500.);
        assert_eq!(c.start(10000), 411000.);
        assert_eq!(c.index(411000.), 9999);
    }
    #[test]
    fn bounds_work_for_large_documents() {
        let mut c = Layout {
            heights: vec![46.; 10000],
            starts: vec![0.; 10001],
            gap: 12.,
            ..Default::default()
        };
        c.rebuild(0);
        for i in [0, 5000, 9999] {
            c.range = c.visible(i as f32 * 58., 800.);
            assert!(c.range.contains(&i) && c.range.len() < 32);
        }
        c.range = c.visible(290000., 800.);
        let first = c.range.start;
        assert_eq!(
            c.measure(
                &[first],
                &[Bounds::new(point(px(0.), px(0.)), size(px(100.), px(96.)))],
                290000.
            ),
            50.
        );
        assert_eq!(c.start(first + 1) - c.start(first), 108.);
        assert_eq!(c.index(290050.), 5000);
    }
}
impl Editor {
    pub(crate) fn wheel(&mut self, e: &ScrollWheelEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.follow = false;
        let ScrollDelta::Lines(d) = e.delta else {
            self.smooth = None;
            return;
        };
        if d.y == 0. || d.x.abs() > d.y.abs() {
            return;
        }
        let limit = self.sheet.max_offset().height;
        if limit <= px(0.) {
            return;
        }
        let y = self.sheet.offset().y;
        let prev = self.smooth.map_or(y, |(_, goal)| goal);
        self.ease_to(
            (prev + px(d.y * self.settings.values.height(0) * 1.6)).clamp(-limit, px(0.)),
            w,
            cx,
        );
        cx.stop_propagation();
        w.prevent_default();
    }
    pub(crate) fn ease_to(&mut self, goal: Pixels, w: &mut Window, cx: &mut Context<Self>) {
        if self.smooth.is_none() {
            self.tools.writing.scroll_tick = Some(std::time::Instant::now());
            cx.on_next_frame(w, Self::animate_scroll);
        }
        self.smooth = Some((self.sheet.offset().y, goal));
        cx.notify();
    }
    fn animate_scroll(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((prior, goal)) = self.smooth.take() else {
            return;
        };
        let mut offset = self.sheet.offset();
        if (offset.y - prior).abs() > px(1.) {
            return;
        }
        let goal = goal.clamp(-self.sheet.max_offset().height, px(0.));
        let dy = goal - offset.y;
        if dy.abs() < px(1.) {
            offset.y = goal;
        } else {
            // Decay by elapsed time, so 60 Hz and 120 Hz displays settle together.
            let now = std::time::Instant::now();
            let elapsed = self
                .tools
                .writing
                .scroll_tick
                .replace(now)
                .map_or(1. / 60., |t| now.duration_since(t).as_secs_f32());
            let tau = if self.tools.writing.typewriter && dy.abs() < px(100.) {
                0.064
            } else {
                0.043
            };
            let rate = 1. - (-elapsed.clamp(0.004, 0.1) / tau).exp();
            offset.y += dy * rate;
            self.smooth = Some((offset.y, goal));
            cx.on_next_frame(w, Self::animate_scroll);
        }
        self.sheet.set_offset(offset);
        cx.notify();
    }
}
