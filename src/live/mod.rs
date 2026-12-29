pub(crate) mod multi;
mod rich;
use super::*;
pub(crate) mod insert_menu;
mod math_input;
mod math_paste;
mod palette;
mod tex_check;
use document::inline::*;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;
mod input;
mod keys;
mod line_clip;
pub(crate) use line_clip::WholeLines;
#[cfg(feature = "layout-test")]
mod smoke_tests;
mod view;
#[cfg(feature = "layout-test")]
pub(crate) use smoke_tests::{block_test, bottom_test, continuous_test, smoke};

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
    session: std::rc::Rc<()>,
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
    fresh_pair: bool,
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
        if matches!(ch, '*' | '$' | '`') && crate::ui::code::language(self.text()).is_some() {
            return false;
        }
        let range = self.selection();
        let at = range.start;
        let before = &self.text()[..at];
        let after = &self.text()[range.end..];
        if before.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1 {
            return false;
        }
        if range.is_empty() && self.closers.contains(&at) {
            // A list marker and a thematic break are not empty emphasis.
            // Replace only generated closers, never a star from the document.
            if self.fresh_pair && after.starts_with('*') && before.ends_with('*') {
                let line = before.rsplit('\n').next().unwrap_or("").trim_start();
                if ch == ' ' && line == "*" {
                    self.select(at..at + 1);
                    self.insert(None, " ", false, None);
                    return true;
                }
                if ch == '*'
                    && line == "**"
                    && after.starts_with("**")
                    && self.closers.contains(&(at + 1))
                {
                    self.select(at..at + 2);
                    self.insert(None, "*", false, None);
                    return true;
                }
            }
            // Only a just-opened empty pair can grow into ** or $$.
            // After stepping over a closer the next one must also be consumed.
            let expand = self.fresh_pair
                && matches!(ch, '*' | '$')
                && before.ends_with(ch)
                && !before.ends_with(&input.repeat(2));
            if after.starts_with(ch) && !expand {
                self.closers.retain(|n| *n != at);
                self.place(at + ch.len_utf8(), false);
                return true;
            }
        }
        if range.is_empty() && ch == '*' && before.ends_with('*') && !self.fresh_pair {
            return false;
        }
        // After stepping over the first generated closer, extend the fence literally.
        if ch == '`' && range.is_empty() && before.ends_with("``") {
            return false;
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
        self.fresh_pair = start == end;
        true
    }
    fn enter_code_block(&mut self, nl: &str) -> bool {
        if self.part.is_some() || self.marked.is_some() || !self.selection().is_empty() {
            return false;
        }
        let at = self.cursor();
        let text = self.text();
        let first = text.lines().next().unwrap_or_default();
        let line = first.trim_start_matches(' ');
        let indent = &first[..first.len() - line.len()];
        if indent.len() > 3 || !(line.starts_with("```") || line.starts_with("~~~")) {
            return false;
        }
        let marker = line.as_bytes()[0] as char;
        let language = line.trim_start_matches(marker);
        if marker == '`' && language.contains('`') {
            return false;
        }
        if at == text.len() && first == text {
            let fence = &line[..line.len() - language.len()];
            let caret = at + nl.len() + indent.len();
            self.insert(
                None,
                &format!("{nl}{indent}{nl}{indent}{fence}"),
                false,
                None,
            );
            self.place(caret, false);
        } else {
            // The live buffer can still belong to the original empty paragraph.
            // Do not let paragraph splitting insert two newlines inside code.
            let before = &text[..at];
            let current = before.rsplit('\n').next().unwrap_or("");
            let fence = &line[..line.len() - language.len()];
            if before.contains('\n')
                && before.split('\n').skip(1).any(|s| {
                    let trim = s.trim();
                    trim.starts_with(fence) && trim.trim_matches(marker).is_empty()
                })
            {
                return false;
            }
            let base = &current[..current.len() - current.trim_start_matches([' ', '\t']).len()];
            let trimmed = current.trim_end();
            let opens = before.contains('\n')
                && (trimmed.ends_with(['{', '[', '('])
                    || (matches!(language.split_whitespace().next(), Some("py" | "python"))
                        && trimmed.ends_with(':')));
            let unit = if base.contains('\t') {
                "\t"
            } else if matches!(
                language.trim(),
                "json" | "yaml" | "javascript" | "typescript" | "js" | "ts"
            ) {
                "  "
            } else {
                "    "
            };
            let mut insert = format!("{nl}{base}");
            if opens {
                insert.push_str(unit);
            }
            let pos = at + insert.len();
            if opens
                && matches!(
                    (trimmed.chars().last(), text[at..].chars().next()),
                    (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
                )
            {
                insert.push_str(nl);
                insert.push_str(base);
            }
            self.insert(None, &insert, false, None);
            self.place(pos, false);
        }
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
        self.fresh_pair = false;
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
        self.multi = Default::default();
        self.tools.jump = None;
        self.update_document(text);
        self.restore_caret(pos, w, cx);
    }
    pub(crate) fn restore_caret(&mut self, pos: usize, w: &mut Window, cx: &mut Context<Self>) {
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
            || (block.code
                && block.source.len() <= 100_000
                && crate::ui::code::language(&self.doc[block.source.clone()]).is_some())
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
    pub(super) fn tab_field(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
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
        if let (Some(_), Some(live)) = (&self.active, &self.live) {
            if live.marked.is_none() {
                self.history
                    .observe_live(&self.doc, self.range(), live.text(), &live.session);
            }
        } else {
            let current = self.snapshot(cx);
            self.history.observe(&self.doc, &current);
        }
        let dirty = self.with_text(cx, |left, body, right| {
            self.saved.len() != left.len() + body.len() + right.len()
                || self
                    .saved
                    .strip_prefix(left)
                    .and_then(|rest| rest.strip_suffix(right))
                    != Some(body)
        });
        self.track_changes(dirty, cx);
        self.message = if self.dirty {
            "尚未保存"
        } else {
            "没有更改"
        }
        .into();
        cx.notify();
    }
    pub(super) fn accept_hint(&mut self, partial: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self
            .hint()
            .map(|s| if partial { prediction::piece(s) } else { s })
            .map(str::to_owned)
        else {
            return;
        };
        if self.prediction.extended && text.contains('↵') {
            if let Some(range) = self.selection_range().filter(|r| r.is_empty()) {
                let tail = self.hint().unwrap()[text.len()..].to_owned();
                self.cancel_ai_hint();
                self.splice_doc(range, &text.replace('↵', &self.newline.repeat(2)), w, cx);
                self.resume_hint(tail);
            }
            return;
        }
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
}
#[cfg(feature = "layout-test")]
thread_local! {static SECOND:std::cell::RefCell<Option<Frame>>=Default::default();}
#[cfg(test)]
mod tests {
    use super::{Live, byte};
    #[test]
    fn markdown_delimiter_typing() {
        let type_chars = |l: &mut Live, text: &str| {
            for c in text.chars() {
                let input = c.to_string();
                if !l.pair(&input) {
                    l.insert(None, &input, false, None);
                }
            }
        };
        for s in [
            "**中文**",
            "**a**后",
            "$$x$$后",
            "$$x$$",
            "***",
            "****",
            "***a***",
            "* item",
            "  * 列表",
            "*a*",
            "$x$",
            "**e\u{301}🌱**",
        ] {
            let mut l = Live::new(String::new());
            type_chars(&mut l, s);
            assert_eq!((l.text(), l.cursor()), (s, s.len()), "{s}");
            assert!(l.closers.is_empty());
        }
        for open in ["**", "$$"] {
            let mut l = Live::new(String::new());
            type_chars(&mut l, open);
            assert_eq!(l.text(), open.repeat(2));
            assert!(l.erase_pair());
            assert!(l.erase_pair());
            assert_eq!(l.text(), "");
        }
        let mut existing = Live::new("*原文".into());
        type_chars(&mut existing, "* ");
        assert_eq!(existing.text(), "* *原文");
    }
    #[test]
    fn triple_backticks() {
        let mut l = Live::new(String::new());
        for (text, at) in [("``", 1), ("``", 2), ("```", 3)] {
            if !l.pair("`") {
                l.insert(None, "`", false, None);
            }
            assert_eq!((l.text(), l.cursor()), (text, at));
        }
        assert!(l.closers.is_empty());
        let mut inline = Live::new(String::new());
        assert!(inline.pair("`"));
        inline.insert(None, "值", false, None);
        assert!(inline.pair("`"));
        assert_eq!((inline.text(), inline.cursor()), ("`值`", 5));
    }
    #[test]
    fn enter_after_backticks() {
        for (open, nl) in [("```", "\n"), ("```rust", "\n"), ("```python", "\r\n")] {
            let mut l = Live::new(open.into());
            l.place(open.len(), false);
            assert!(l.enter_code_block(nl));
            assert_eq!(l.cursor(), open.len() + nl.len());
            l.insert(None, "π", false, None);
            assert!(l.enter_code_block(nl));
            assert_eq!(l.text(), format!("{open}{nl}π{nl}{nl}```"));
        }
        let mut l = Live::new("```rust\ncode\n```".into());
        l.place(7, false);
        assert!(l.enter_code_block("\n"));
        assert_eq!(l.text(), "```rust\n\ncode\n```");
        for text in ["`x`", "正文```", "```x```"] {
            let mut l = Live::new(text.into());
            l.place(text.len(), false);
            assert!(!l.enter_code_block("\n"));
        }
    }
    #[test]
    fn code_indent_respects_pairs_and_fences() {
        for (start, end, nl, expected) in [
            ("~~~python\r\n  if 测试:", "\r\n~~~", "\r\n", "\r\n      "),
            ("```rust\n\tfn f(){", "}\n```", "\n", "\n\t\t\n\t"),
            ("```json\n  [", "]\n```", "\n", "\n    \n  "),
        ] {
            let mut l = Live::new(format!("{start}{end}"));
            l.place(start.len(), false);
            assert!(l.enter_code_block(nl));
            assert_eq!(l.text(), format!("{start}{expected}{end}"));
            assert_eq!(
                l.cursor(),
                start.len() + nl.len() + expected[nl.len()..].split(nl).next().unwrap().len()
            );
        }
    }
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
    fn ime_replaces_composition_without_eating_surrounding_text() {
        let mut l = Live::new("🌱你好。".into());
        l.insert(Some(2..4), "zhong", true, Some(5..5));
        assert_eq!(l.text(), "🌱zhong。");
        l.insert(None, "中文", true, Some(1..1));
        assert_eq!(l.state.utf16(l.state.cursor), 3);
        l.insert(None, "中文", false, None);
        assert_eq!(l.text(), "🌱中文。");
        assert!(l.marked.is_none());
        l.insert(None, "pin", true, None);
        l.insert(None, "", false, None);
        assert_eq!(l.text(), "🌱中文。");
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
