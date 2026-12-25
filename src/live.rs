use super::*;
#[path = "math_input.rs"]
mod math_input;
use document::inline::*;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Default)]
struct State {
    text: String,
    anchor: usize,
    cursor: usize,
}
impl State {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn utf16(&self, i: usize) -> usize {
        self.text[..i].encode_utf16().count()
    }
    fn units(&self, r: Range<usize>) -> Range<usize> {
        self.utf16(r.start)..self.utf16(r.end)
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        byte(&self.text, r.start)..byte(&self.text, r.end)
    }
}
fn byte(s: &str, n: usize) -> usize {
    let mut left = n;
    for (i, c) in s.char_indices() {
        if left < c.len_utf16() {
            return i;
        }
        left -= c.len_utf16();
    }
    s.len()
}
#[derive(Clone)]
struct Frame {
    ghost: Range<usize>,
    layout: TextLayout,
    view: Rc<Projection>,
    height: Pixels,
}
impl Frame {
    fn hit(&self, p: Point<Pixels>) -> usize {
        let i = self.layout.index_for_position(p).unwrap_or_else(|i| i);
        let offset = i.saturating_sub(self.ghost.start).min(self.ghost.len());
        self.view.source(i - offset)
    }
    fn point(&self, i: usize) -> Point<Pixels> {
        let index = self.view.visible(i);
        self.layout
            .position_for_index(if index > self.ghost.start {
                index + self.ghost.len()
            } else {
                index
            })
            .unwrap_or(self.layout.bounds().origin)
    }
}
#[derive(Default)]
pub(super) struct Live {
    choices: Option<math_input::Choices>,
    input_changed: bool,
    pub part: Option<usize>,
    pub cell: bool,
    pub preview: Vec<Block>,
    state: State,
    pub(super) marked: Option<Range<usize>>,
    frame: Option<Frame>,
    pub(super) drag: bool,
    closers: Vec<usize>,
}
fn closing(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '（' => '）',
        '【' => '】',
        '《' => '》',
        '“' => '”',
        '‘' => '’',
        '「' => '」',
        '『' => '』',
        '"' | '\'' | '`' | '*' | '$' => c,
        _ => return None,
    })
}
impl Live {
    fn pair(&mut self, input: &str) -> bool {
        let Some(ch) = input.chars().next().filter(|c| c.len_utf8() == input.len()) else {
            return false;
        };
        let range = self.selection();
        let at = range.start;
        let before = &self.text()[..at];
        let after = &self.text()[range.end..];
        if before.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1 {
            return false;
        }
        if range.is_empty()
            && after.starts_with(ch)
            && self.closers.contains(&at)
            && !(matches!(ch, '*' | '$' | '`')
                && before.ends_with(ch)
                && !before.ends_with(&input.repeat(2)))
        {
            self.closers.retain(|n| *n != at);
            self.place(at + ch.len_utf8(), false);
            return true;
        }
        let Some(close) = closing(ch) else {
            return false;
        };
        if range.is_empty()
            && close == ch
            && (after.starts_with(char::is_alphanumeric)
                || (ch == '\'' && before.ends_with(char::is_alphanumeric))
                || (ch == '*' && before.ends_with(char::is_alphanumeric)))
        {
            return false;
        }
        let start = at + input.len();
        let end = start + range.len();
        let wrapped = format!("{ch}{}{close}", &self.text()[range]);
        self.insert(None, &wrapped, false, None);
        self.select(start..end);
        self.closers.push(end);
        true
    }
    fn erase_pair(&mut self) -> bool {
        let at = self.state.cursor;
        if !self.selection().is_empty() || !self.closers.contains(&at) {
            return false;
        }
        let Some(left) = self.text()[..at].chars().next_back() else {
            return false;
        };
        let Some(right) = closing(left) else {
            return false;
        };
        if !self.text()[at..].starts_with(right) {
            return false;
        }
        self.select(at - left.len_utf8()..at + right.len_utf8());
        self.insert(None, "", false, None);
        true
    }
    pub(super) fn cursor(&self) -> usize {
        self.state.cursor
    }
    pub(super) fn selection(&self) -> Range<usize> {
        self.state.selection()
    }
    pub(super) fn select(&mut self, r: Range<usize>) {
        self.place(r.start, false);
        self.place(r.end, true);
    }
    pub(super) fn apply_format(
        &mut self,
        range: Range<usize>,
        value: &str,
        selection: Range<usize>,
    ) {
        self.select(range);
        self.insert(None, value, false, None);
        self.select(selection);
    }
    pub fn new(text: String) -> Self {
        let cursor = text
            .find("](")
            .filter(|_| text.contains("!["))
            .map(|i| i + 2)
            .or_else(|| {
                text.find('$')
                    .map(|i| i + if text[i..].starts_with("$$") { 2 } else { 1 })
            })
            .unwrap_or(0);
        Self {
            preview: preview(&text),
            state: State {
                text,
                cursor,
                anchor: cursor,
            },
            ..Default::default()
        }
    }
    pub fn text(&self) -> &str {
        &self.state.text
    }
    fn place(&mut self, p: usize, extend: bool) {
        self.choices = None;
        let p = self.text().floor_char_boundary(p.min(self.text().len()));
        self.state.cursor = p;
        if !extend {
            self.state.anchor = p;
        }
    }
    fn insert(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        composing: bool,
        sel: Option<Range<usize>>,
    ) {
        let range = r
            .map(|r| self.state.bytes(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.state.selection());
        let escaped;
        let s = if self.cell && !composing && s.contains(['|', '\n', '\r']) {
            escaped = document::cell_input(&self.text()[..range.start], s);
            &escaped
        } else {
            s
        };
        let a = range.start;
        self.closers.retain_mut(|pos| {
            if *pos < range.start {
                return true;
            }
            if *pos < range.end {
                return false;
            }
            *pos = *pos - range.len() + s.len();
            true
        });
        self.state.text.replace_range(range, s);
        self.marked = (composing && !s.is_empty()).then_some(a..a + s.len());
        self.place(a + s.len(), false);
        if let Some(r) = sel {
            self.state.anchor = a + byte(s, r.start);
            self.state.cursor = a + byte(s, r.end);
        }
        self.frame = None;
        self.input_changed = true;
        self.preview = preview(self.text());
    }
}
fn preview(text: &str) -> Vec<Block> {
    if text.contains('$')
        || text.contains("![")
        || text.contains('|')
        || text.starts_with(['-', '*', '+'])
        || text.starts_with(|c: char| c.is_ascii_digit())
    {
        blocks(text)
    } else {
        vec![]
    }
}
impl Editor {
    fn drag_to(&mut self, index: usize, frame: &Frame, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(l) = self.live.as_ref().filter(|l| l.drag && l.part.is_none()) else {
            return;
        };
        if self.active == Some(index) {
            self.span = None;
            return;
        }
        self.span = Some((
            self.range().start + l.state.anchor,
            self.block_start(index) + frame.hit(p),
        ));
        cx.notify();
    }
    pub(super) fn block_start(&self, n: usize) -> usize {
        let at = self.blocks[n].source.start;
        if let (Some(index), Some(l)) = (self.active, &self.live)
            && index < n
        {
            return at - self.range().len() + l.text().len();
        }
        at
    }
    pub(super) fn selected_doc(&self) -> Option<Range<usize>> {
        self.span.map(|(a, b)| a.min(b)..a.max(b))
    }
    pub(super) fn restore_doc(
        &mut self,
        text: String,
        pos: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_ai_hint();
        self.span = None;
        self.active = None;
        self.live = None;
        self.raw = false;
        self.update_document(text);
        let pos = self.doc.floor_char_boundary(pos.min(self.doc.len()));
        let idx = self
            .blocks
            .iter()
            .position(|b| b.source.start <= pos && pos <= b.source.end)
            .unwrap_or_else(|| {
                let n = self.blocks.partition_point(|b| b.source.end < pos);
                let mut blank = blocks("").remove(0);
                blank.source = pos..pos;
                self.layout_cache.invalidate_from(n);
                self.blocks.insert(n, blank);
                n
            });
        let block = &self.blocks[idx];
        let part = block
            .fields
            .iter()
            .position(|f| f.editable && f.source.start <= pos && pos <= f.source.end);
        if part.is_some()
            || block.inline.is_some()
            || !block.maths.is_empty()
            || !block.images.is_empty()
        {
            self.edit_part(idx, part, false, w, cx);
            let start = self.range().start;
            if let Some(l) = &mut self.live {
                l.place(pos.saturating_sub(start), false);
            }
        } else {
            w.focus(&self.focus);
        }
        self.changed(cx);
    }
    pub(super) fn splice_doc(
        &mut self,
        range: Range<usize>,
        insert: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.snapshot(cx);
        let mut after = before.clone();
        let pos = range.start + insert.len();
        after.replace_range(range, insert);
        self.history.observe(&before, &after);
        self.restore_doc(after, pos, w, cx);
    }
    fn doc_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return false;
        }
        if m.platform && key == "z" {
            let current = self.snapshot(cx);
            if let Some((s, at)) = self.history.step(m.shift, &current) {
                self.restore_doc(s, at, w, cx);
            }
            return true;
        }
        if m.platform && key == "a" && self.live.as_ref().is_none_or(|l| l.part.is_none()) {
            if self.active.is_none()
                && let Some(i) = self.blocks.iter().position(|b| {
                    b.inline.is_some()
                        || !b.fields.is_empty()
                        || !b.maths.is_empty()
                        || !b.images.is_empty()
                })
            {
                self.edit(i, false, w, cx);
            }
            self.span = Some((0, self.snapshot(cx).len()));
            cx.notify();
            return true;
        }
        let nl = self.newline;
        if let Some(r) = self.selected_doc() {
            match (m.platform, key) {
                (true, "c" | "x") => {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.snapshot(cx)[r.clone()].to_owned(),
                    ));
                    if key == "x" {
                        self.splice_doc(r, "", w, cx);
                    }
                }
                (true, "v") => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                        self.splice_doc(r, &t, w, cx);
                    }
                }
                (false, "backspace" | "delete") => self.splice_doc(r, "", w, cx),
                (false, "enter") => {
                    self.splice_doc(r, &nl.repeat(if m.shift { 1 } else { 2 }), w, cx)
                }
                (_, "left" | "up" | "right" | "down") => {
                    let back = matches!(key, "left" | "up");
                    let doc = self.snapshot(cx);
                    if m.shift {
                        let (a, b) = self.span.unwrap();
                        let tip = if back {
                            doc[..b]
                                .grapheme_indices(true)
                                .next_back()
                                .map_or(0, |(p, _)| p)
                        } else {
                            b + doc[b..].graphemes(true).next().map_or(0, str::len)
                        };
                        if a == tip {
                            self.restore_doc(doc, a, w, cx);
                        } else {
                            self.span = Some((a, tip));
                            cx.notify();
                        }
                    } else {
                        self.restore_doc(doc, if back { r.start } else { r.end }, w, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        let (Some(n), Some(l)) = (self.active, &self.live) else {
            return false;
        };
        if m.platform || l.part.is_some() || self.blocks[n].inline.is_none() {
            return false;
        }
        let start = self.range().start;
        let cur = l.state.cursor;
        let sel = l.state.selection();
        if key == "enter"
            && !m.shift
            && l.preview
                .iter()
                .all(|b| b.fields.is_empty() && b.maths.is_empty() && b.images.is_empty())
        {
            self.splice_doc(start + sel.start..start + sel.end, &nl.repeat(2), w, cx);
            return true;
        }
        let back = matches!(key, "left" | "up" | "backspace") && cur == 0;
        let forward = matches!(key, "right" | "down" | "delete") && cur == l.text().len();
        if !back && !forward {
            return false;
        }
        let Some(next) = n
            .checked_add_signed(if back { -1 } else { 1 })
            .filter(|i| self.blocks.get(*i).is_some_and(|b| b.inline.is_some()))
        else {
            return false;
        };
        let other = self.block_start(next)
            + if back {
                self.blocks[next].source.len()
            } else {
                0
            };
        if matches!(key, "backspace" | "delete") && sel.is_empty() {
            let here = start + cur;
            let gap = here.min(other)..here.max(other);
            if self.snapshot(cx)[gap.clone()].trim().is_empty() {
                self.splice_doc(gap, "", w, cx);
                return true;
            }
        } else if m.shift && !matches!(key, "backspace" | "delete") {
            self.span = Some((start + l.state.anchor, other));
            cx.notify();
            return true;
        }
        false
    }
    pub(super) fn tab_field(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(w) && self.list_key(Some(back), w, cx) {
            return;
        }
        let (Some(index), Some(l)) = (self.active, &self.live) else {
            return;
        };
        if !self.focus.is_focused(w) || l.marked.is_some() {
            return;
        }
        if let Some(n) = l
            .part
            .and_then(|p| p.checked_add_signed(if back { -1 } else { 1 }))
            && self.blocks[index].fields.get(n).is_some_and(|f| f.editable)
        {
            self.edit_part(index, Some(n), false, w, cx);
            if back && let Some(l) = &mut self.live {
                l.place(l.text().len(), false);
            }
        }
    }
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let mut typed = false;
        if let Some(l) = &mut self.live
            && std::mem::take(&mut l.input_changed)
        {
            l.choices = l.choices(&self.formulas);
            if l.text().contains('$') {
                self.defer_math(cx);
            }
            typed = true;
        }
        self.prediction_changed(typed, cx);
        self.follow = true;
        let current = self.snapshot(cx);
        if self.live.as_ref().is_none_or(|l| l.marked.is_none()) {
            self.history.observe(&self.doc, &current);
        }
        self.track_changes(current != self.saved, cx);
        self.message = if self.dirty {
            "尚未保存"
        } else {
            "没有更改"
        }
        .into();
        cx.notify();
    }
    pub(super) fn accept_hint(&mut self, partial: bool, cx: &mut Context<Self>) {
        let Some(text) = self
            .hint()
            .map(|s| if partial { prediction::piece(s) } else { s })
            .map(str::to_owned)
        else {
            return;
        };
        let complete = self.hint() == Some(text.as_str());
        if let Some(l) = &mut self.live
            && l.selection().is_empty()
            && l.marked.is_none()
            && self.span.is_none()
        {
            l.insert(None, &text, false, None);
            self.changed(cx);
            if complete {
                self.cancel_ai_hint();
            }
        }
        cx.notify();
    }
    pub(super) fn live_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(w) {
            return;
        }
        if self.tools.open {
            return;
        }
        if self.format_key(&event.keystroke, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if event.keystroke.key == "tab" && self.hint().is_some() {
            self.accept_hint(event.keystroke.modifiers.shift, cx);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if !event.keystroke.modifiers.platform && self.choice_key(&event.keystroke.key, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if event.keystroke.modifiers.platform
            && event.keystroke.key == "v"
            && self.paste_image(w, cx)
        {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let key = &event.keystroke;
        let smart = !key.modifiers.platform
            && match key.key.as_str() {
                "enter" if !key.modifiers.shift => self.list_key(None, w, cx),
                "tab" if !key.modifiers.control && !key.modifiers.alt => {
                    self.list_key(Some(key.modifiers.shift), w, cx)
                }
                _ => false,
            };
        if smart || self.doc_key(event, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let Some(l) = self.live.as_mut() else { return };
        if l.marked.is_some() {
            return;
        }
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if !m.platform && key == "backspace" && l.erase_pair() {
            cx.stop_propagation();
            w.prevent_default();
            self.changed(cx);
            return;
        }
        let i = l.state.cursor;
        let sel = l.state.selection();
        if let (Some(index), Some(p)) = (self.active, l.part) {
            let b = &self.blocks[index];
            let f = &b.fields[p];
            let columns = b.align.len().max(1) as isize;
            let delta = match key {
                "enter" if l.cell => Some(if m.shift { -columns } else { columns }),
                "left" if !m.shift && i == 0 => Some(-1),
                "right" if !m.shift && i == l.text().len() => Some(1),
                "up" if !m.shift && i == 0 => Some(-columns),
                "down" if !m.shift && i == l.text().len() => Some(columns),
                _ => None,
            };
            if let Some(d) = delta {
                if let Some(next) = p
                    .checked_add_signed(d)
                    .filter(|n| b.fields.get(*n).is_some_and(|f| f.editable))
                {
                    self.edit_part(index, Some(next), false, w, cx);
                    if d < 0
                        && let Some(l) = &mut self.live
                    {
                        l.place(l.text().len(), false);
                    }
                } else if key == "enter" && !m.shift && p + columns as usize >= b.fields.len() {
                    let at = b.source.start;
                    let end = b.source.end - f.source.len() + l.text().len();
                    let prefix = self.doc[b.source.clone()].lines().next().unwrap_or("");
                    let indent =
                        &prefix[..prefix.len() - prefix.trim_start_matches(['>', ' ', '\t']).len()];
                    let nl = self.newline;
                    let row = format!("{nl}{indent}|{}", "   |".repeat(columns as usize));
                    self.finish(cx);
                    let before = self.doc.clone();
                    self.doc.insert_str(end, &row);
                    self.history.observe(&before, &self.doc);
                    self.blocks = blocks(&self.doc);
                    if let Some(n) = self
                        .blocks
                        .iter()
                        .position(|b| b.source.start == at && !b.rows.is_empty())
                    {
                        self.edit_part(n, Some(p + columns as usize), false, w, cx);
                    }
                    self.changed(cx);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
            if key == "enter"
                && !m.shift
                && let Some(mark) = f.bullet.as_deref()
            {
                let line = self.doc[..f.source.start].rsplit('\n').next().unwrap_or("");
                let indent = &line[..line.len() - line.trim_start_matches([' ', '\t', '>']).len()];
                let bullet = if mark.len() > 1
                    && let Ok(n) = mark[..mark.len() - 1].parse::<usize>()
                {
                    format!("{}{}", n + 1, &mark[mark.len() - 1..])
                } else {
                    mark.to_owned()
                };
                let nl = self.newline;
                let task = if f.task.is_some() { "[ ] " } else { "" };
                let prefix = format!("{nl}{indent}{bullet} {task}");
                let target = f.source.start + sel.start + prefix.len();
                l.insert(None, &prefix, false, None);
                self.changed(cx);
                self.finish(cx);
                if let Some((idx, k)) = self.blocks.iter().enumerate().find_map(|(n, b)| {
                    b.fields
                        .iter()
                        .position(|f| f.source.start == target)
                        .map(|k| (n, k))
                }) {
                    self.edit_part(idx, Some(k), false, w, cx);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
        }
        // Transfer focus only across adjacent editable text, never skip a table or image.
        if !m.platform && !m.shift && sel.is_empty() {
            let back = matches!(key, "left" | "up") && i == 0;
            let forward = matches!(key, "right" | "down") && i == l.text().len();
            if (back || forward)
                && let Some(index) = self.active
                && let Some(other) = index.checked_add_signed(if back { -1 } else { 1 })
                && self.blocks.get(other).is_some_and(|b| b.inline.is_some())
            {
                self.edit(other, false, w, cx);
                if back && let Some(next) = &mut self.live {
                    next.place(next.text().len(), false);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
        }
        let prev = || {
            l.text()[..i]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(p, _)| p)
        };
        let next = || i + l.text()[i..].graphemes(true).next().map_or(0, str::len);
        match (m.platform, key) {
            (true, "a") => {
                l.state.anchor = 0;
                l.state.cursor = l.text().len();
            }
            (true, "c" | "x") => {
                if !sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(l.text()[sel].to_owned()));
                    if key == "x" {
                        l.insert(None, "", false, None);
                    }
                }
            }
            (true, "v") => {
                if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    l.insert(None, &t, false, None);
                }
            }
            (true, "left") | (_, "home") => l.place(0, m.shift),
            (true, "right") | (_, "end") => l.place(l.text().len(), m.shift),
            (false, "left") => l.place(
                if !m.shift && !sel.is_empty() {
                    sel.start
                } else {
                    prev()
                },
                m.shift,
            ),
            (false, "right") => l.place(
                if !m.shift && !sel.is_empty() {
                    sel.end
                } else {
                    next()
                },
                m.shift,
            ),
            (false, "up" | "down") => {
                if let Some(f) = &l.frame {
                    let mut p = f.point(i);
                    p.y += if key == "up" {
                        -f.height / 2.
                    } else {
                        f.height * 1.5
                    };
                    l.place(f.hit(p), m.shift);
                }
            }
            (false, "delete" | "backspace") => {
                if sel.is_empty() {
                    let target = if key == "delete" { next() } else { prev() };
                    l.place(target, true);
                }
                l.insert(None, "", false, None);
            }
            (false, "enter") => {
                let newline = self.newline;
                l.insert(None, newline, false, None)
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
        self.changed(cx);
    }
}
impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let s = &self.live.as_ref()?.state;
        let r = s.bytes(r);
        *actual = Some(s.units(r.clone()));
        Some(s.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let s = &self.live.as_ref()?.state;
        Some(UTF16Selection {
            range: s.units(s.selection()),
            reversed: s.cursor < s.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let l = self.live.as_ref()?;
        Some(l.state.units(l.marked.clone()?))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.live {
            l.input_changed |= l.marked.take().is_some();
            self.changed(cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(sel) = self.selected_doc() {
            self.splice_doc(sel, text, w, cx);
            return;
        }
        if let Some(l) = &mut self.live {
            if r.is_some() || l.marked.is_some() || !l.pair(text) {
                l.insert(r, text, false, None);
            }
            self.changed(cx);
            if matches!(text, "[" | "/" | "[[" | "@") {
                self.suggest_nav(w, cx);
            }
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(range) = self.selected_doc() {
            let mut doc = self.snapshot(cx);
            let pos = range.start;
            doc.replace_range(range, "");
            self.restore_doc(doc, pos, w, cx);
        }
        if let Some(l) = &mut self.live {
            l.insert(r, text, true, sel);
            self.changed(cx);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let l = self.live.as_ref()?;
        let Some(f) = &l.frame else {
            return Some(bounds);
        };
        Some(Bounds::new(
            f.point(byte(l.text(), r.start)),
            size(px(1.), f.height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let l = self.live.as_ref()?;
        Some(l.state.utf16(l.frame.as_ref()?.hit(p)))
    }
}
fn style(flags: u8) -> HighlightStyle {
    HighlightStyle {
        font_weight: (flags & BOLD != 0).then_some(FontWeight::BOLD),
        font_style: (flags & ITALIC != 0).then_some(FontStyle::Italic),
        color: if flags & MARK != 0 {
            Some(ink::muted().into())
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
    pub(super) fn inline_view(&self, i: usize, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .relative()
            .group("paragraph")
            .child(self.field_view(i, None, cx))
            .child(
                div()
                    .id(("drag-block", i))
                    .absolute()
                    .left(-px(20.))
                    .top(px(6.))
                    .cursor_pointer()
                    .text_color(ink::muted())
                    .opacity(0.)
                    .group_hover("paragraph", |d| d.opacity(1.))
                    .child("⠿")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_drag(smart::DragBlock(i), |info, _, _, cx| {
                        cx.new(|_| info.clone())
                    }),
            )
            .on_drop(cx.listener(move |s, b: &smart::DragBlock, w, cx| s.move_block(b.0, i, w, cx)))
    }
    pub(super) fn field_view(&self, i: usize, part: Option<usize>, cx: &mut Context<Self>) -> Div {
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
                Some(l.state.cursor),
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
        let prefs = &self.settings.values;
        let height = px(prefs.height(view.heading));
        let ghost = live.and_then(|l| self.hint().map(|g| (view.visible(l.cursor()), g)));
        let ghost_range = ghost.map_or(0..0, |(at, g)| at..at + g.len());
        let build = || {
            let mut label = view.text.clone();
            if label.is_empty() || label.ends_with('\n') {
                label.push('\u{200b}');
            }
            let mut marks = math_input::highlights(&view, live);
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
            let runs = prefs.runs(&label, marks, view.heading > 0, false);
            (SharedString::from(label), runs)
        };
        let text = if part.is_none() && !active && self.span.is_none() {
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
        let mut row = div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .cursor_text()
            .rounded_md()
            .line_height(height)
            .when(view.heading > 0, |d| {
                d.font_weight(FontWeight::BOLD)
                    .text_size(px(prefs.heading(view.heading)))
            })
            .child(text)
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) || part.is_some() {
                    return;
                }
                s.drag_to(i, &drag_frame, e.position, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    let at = click.hit(e.position);
                    if e.modifiers.platform {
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
        if let Some(l) = live {
            let cursor = l.state.cursor;
            let caret = self.span.is_none();
            let focus = self.focus.clone();
            let entity = cx.entity();
            row = row
                .bg(prefs.paragraph_color())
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
                    cx.listener(|s, _, _, _| {
                        if let Some(l) = s.live.as_mut() {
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
                                    let dy = if y < bounds.top() {
                                        bounds.top() - y + px(12.)
                                    } else if y + height > bounds.bottom() {
                                        bounds.bottom() - y - height - px(12.)
                                    } else {
                                        px(0.)
                                    };
                                    if dy != px(0.) && bounds.size.height > height {
                                        s.sheet.set_offset(s.sheet.offset() + point(px(0.), dy));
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
            row = row.children(self.completion_bar(cx));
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
        row
    }
}
#[cfg(feature = "layout-test")]
thread_local! {static SECOND:std::cell::RefCell<Option<Frame>>=Default::default();}
#[cfg(feature = "layout-test")]
pub(super) fn continuous_test(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = "甲😀乙\r\n\r\n末".into();
        s.newline = "\r\n";
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for (keys, expected) in [
                ("right enter", "甲\r\n\r\n😀乙\r\n\r\n末"),
                ("backspace", "甲😀乙\r\n\r\n末"),
                ("cmd-right shift-right shift-right x", "甲😀乙x"),
                ("cmd-z", "甲😀乙\r\n\r\n末"),
                ("cmd-shift-z", "甲😀乙x"),
                ("cmd-right enter", "甲😀乙x\r\n\r\n"),
                ("y", "甲😀乙x\r\n\r\ny"),
                ("cmd-left left z", "甲😀乙xz\r\n\r\ny"),
                ("cmd-z cmd-z", "甲😀乙x\r\n\r\n"),
                ("cmd-a x", "x"),
                ("cmd-z", "甲😀乙x\r\n\r\n"),
            ] {
                for k in keys.split_whitespace() {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(220))
                        .await;
                    cx.update(|w, cx| {
                        w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
                    })
                    .unwrap();
                }
                cx.update(|_, cx| {
                    let s = editor.read(cx);
                    eprintln!("{keys}: {:?}", s.snapshot(cx));
                    assert_eq!(s.snapshot(cx), expected);
                    assert_eq!(s.dirty, expected != s.saved);
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| s.restore_doc("abc\n\ndef".into(), 0, w, cx));
            })
            .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(350))
                .await;
            cx.update(|_, cx| {
                editor.update(cx, |s, cx| {
                    s.live.as_mut().unwrap().drag = true;
                    SECOND.with(|target| {
                        let f = target.borrow();
                        let f = f.as_ref().unwrap();
                        let p = f.point(3) + point(px(10.), px(10.));
                        s.drag_to(1, f, p, cx);
                    });
                });
                let range = editor.read(cx).selected_doc();
                eprintln!("drag: {range:?}");
                assert_eq!(range, Some(0..8));
            })
            .unwrap();
            std::process::exit(0);
        })
        .detach();
}
#[cfg(feature = "layout-test")]
pub(super) fn smoke(editor: Entity<Editor>, window: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = "**墨页** 与 *排版*".to_string();
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, window, cx);
    });
    window
        .to_async(cx)
        .spawn(async move |cx| {
            for (key, expected) in [
                ("right", "**墨页** 与 排版"),
                ("cmd-right", "墨页 与 排版"),
                ("x", "墨页 与 排版x"),
                ("backspace", "墨页 与 排版"),
                ("cmd-z", "墨页 与 排版x"),
                ("cmd-shift-z", "墨页 与 排版"),
            ] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                cx.update(|w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                cx.update(|_, cx| {
                    let s = editor.read(cx);
                    let frame = s.live.as_ref().unwrap().frame.as_ref().unwrap();
                    eprintln!("{key}: {}", frame.view.text);
                    assert_eq!(frame.view.text, expected);
                    assert_eq!(s.snapshot(cx) == s.saved, !expected.ends_with('x'));
                })
                .unwrap();
            }
            std::process::exit(0);
        })
        .detach();
}
#[cfg(feature = "layout-test")]
pub(super) fn block_test(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = "| A | B |\n|---|---|\n| x | y |\n\n- 项目\n\n![图](Inkstone.png)\n\n$$x$$".into();
        s.path = Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sample.md"));
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit_part(0, Some(2), false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for step in 0..7 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(650))
                    .await;
                cx.update(|w, cx| {
                    let press = |key: &str, w: &mut Window, cx: &mut App| {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    };
                    match step {
                        0 => {
                            press("a", w, cx);
                            press("tab", w, cx);
                        }
                        1 => {
                            press("b", w, cx);
                            press("enter", w, cx);
                            editor.update(cx, |s, cx| {
                                assert_eq!(s.blocks[0].rows.len(), 3);
                                assert!(
                                    s.snapshot(cx).contains("| ax | by |"),
                                    "{:?}",
                                    s.snapshot(cx)
                                );
                                s.edit(1, false, w, cx);
                            });
                        }
                        2 => {
                            press("cmd-right", w, cx);
                            press("enter", w, cx);
                        }
                        3 => {
                            press("c", w, cx);
                            editor.update(cx, |s, cx| {
                                assert!(s.snapshot(cx).contains("- 项目\n- c"));
                                s.edit(2, false, w, cx);
                            });
                        }
                        4 => editor.update(cx, |s, cx| {
                            s.replace_text_in_range(Some(2..3), "图标", w, cx);
                            assert_eq!(
                                s.live.as_ref().unwrap().preview[0].images,
                                ["Inkstone.png"]
                            );
                        }),
                        5 => editor.update(cx, |s, cx| {
                            s.edit(3, false, w, cx);
                            s.replace_text_in_range(Some(2..3), "y^2", w, cx);
                        }),
                        _ => {
                            let s = editor.read(cx);
                            assert_eq!(s.live.as_ref().unwrap().preview[0].maths[0].1, "y^2");
                            assert!(s.snapshot(cx).ends_with("![图标](Inkstone.png)\n\n$$y^2$$"));
                        }
                    }
                    eprintln!("block test step {step} passed");
                })
                .unwrap();
            }
            for _ in 0..40 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                if cx
                    .update(|_, cx| {
                        editor
                            .read(cx)
                            .math_cache
                            .get(&("y^2".to_string(), true))
                            .is_some_and(Option::is_some)
                    })
                    .unwrap()
                {
                    eprintln!("updated LaTeX rendered");
                    std::process::exit(0);
                }
            }
            std::process::exit(1);
        })
        .detach();
}
#[cfg(test)]
mod tests {
    use super::{Live, byte};
    #[test]
    fn smart_symbols() {
        let mut l = Live::new(String::new());
        assert!(l.pair("（"));
        assert!(l.pair("["));
        assert_eq!(l.text(), "（[]）");
        assert!(l.erase_pair());
        l.insert(None, "甲", false, None);
        assert!(l.pair("）"));
        assert_eq!(l.cursor(), 9);
        l.select(3..6);
        assert!(l.pair("*"));
        assert!(l.pair("*"));
        assert_eq!(l.text(), "（**甲**）");
        assert!(!l.pair("abc"));
        let mut word = Live::new("don".into());
        word.place(3, false);
        assert!(!word.pair("'"));
    }
    #[test]
    fn compose_chinese_next_to_emoji() {
        let mut l = Live::new("😀**字**".into());
        l.place(4, false);
        l.insert(None, "zh", true, Some(2..2));
        l.insert(None, "中", false, None);
        assert_eq!(l.text(), "😀中**字**");
        assert!(l.marked.is_none());
        assert_eq!(l.state.utf16(l.state.cursor), 3);
        assert_eq!(byte(l.text(), 2), 4);
    }
    #[test]
    fn colored_tex_inside_chinese_text() {
        let l = Live::new(r"中文 $\frac{x_2}{y^3}$ 结尾".into());
        let view = super::project(l.text(), Some(10), 0..0, None);
        let marks = super::math_input::highlights(&view, Some(&l));
        for token in [r"\frac", "{", "x", "_", "2", "^"] {
            assert!(
                marks
                    .iter()
                    .any(|(r, s)| &view.text[r.clone()] == token && s.color.is_some()),
                "{token}"
            );
        }
        assert!(
            marks
                .iter()
                .all(|(r, _)| !view.text[r.clone()].contains("中文"))
        );
    }
}
