use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;
pub const COLORS: [&str; 4] = ["#d64b48", "#2572cf", "#12846c", "#8750bc"];
pub const DARK_COLORS: [u32; 4] = [0xff918c, 0x87bdff, 0x5edabb, 0xd9b3ff];
pub fn text_color(flags: u16, dark: bool) -> Option<u32> {
    let i = ((flags >> 8) as usize).checked_sub(1)?;
    if dark {
        DARK_COLORS.get(i).copied()
    } else {
        u32::from_str_radix(&COLORS.get(i)?[1..], 16).ok()
    }
}
pub fn color_tag(color: &str) -> String {
    format!("<span style=\"color:{color}\">")
}
pub fn color_index(tag: &str) -> Option<usize> {
    COLORS.iter().position(|color| color_tag(color) == tag)
}
pub const BOLD: u16 = 1;
pub const ITALIC: u16 = 2;
pub const CODE: u16 = 4;
pub const LINK: u16 = 8;
pub const MARK: u16 = 16;
pub const STRIKE: u16 = 32;
pub const SELECT: u16 = 64;
pub const IME: u16 = 128;

// Only edit the original Markdown. Map displayed byte offsets back to its slices.
#[derive(Debug, Default)]
pub struct Projection {
    pub text: String,
    pub runs: Vec<(Range<usize>, u16)>,
    pub heading: u8,
    segments: Vec<(Range<usize>, usize)>,
}
impl Projection {
    pub fn source(&self, at: usize) -> usize {
        let at = self.text.floor_char_boundary(at.min(self.text.len()));
        for (r, start) in &self.segments {
            if at <= start + r.len() {
                return r.start + at.saturating_sub(*start);
            }
        }
        self.segments.last().map_or(0, |(r, _)| r.end)
    }
    pub fn visible(&self, at: usize) -> usize {
        for (r, start) in &self.segments {
            if at <= r.end {
                return start + at.saturating_sub(r.start);
            }
        }
        self.text.len()
    }
}
// Escaped brackets and nested labels can contain a literal "](".
fn label_end(token: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in token.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return token[i..].starts_with("](").then_some(i);
                }
            }
            _ => {}
        }
    }
    None
}
#[cfg(test)]
mod marker_tests {
    #[test]
    fn only_active_syntax_is_revealed() {
        let s = "## **标题** 与 [说明](url)";
        assert_eq!(super::project(s, None, 0..0, None).text, "标题 与 说明");
        assert_eq!(
            super::project(s, Some(5), 0..0, None).text,
            "## **标题** 与 说明"
        );
        assert_eq!(
            super::project(s, Some(s.len() - 1), 0..0, None).text,
            "## 标题 与 [说明](url)"
        );
        assert_eq!(super::label_end("[a[b](c)](d)"), Some(8));
    }
}
pub fn project(
    src: &str,
    caret: Option<usize>,
    selected: Range<usize>,
    marked: Option<Range<usize>>,
) -> Projection {
    let mut view = Projection::default();
    let mut styles = vec![0u16; src.len()];
    let mut hide = vec![false; src.len()];
    let mut delimit = |whole: Range<usize>, body: Range<usize>, style: u16, heading: bool| {
        if body.start > body.end || body.end > whole.end || body.start < whole.start {
            return;
        }
        let show = caret.is_some_and(|c| {
            if heading {
                (whole.start..=body.end).contains(&c)
            } else {
                c > whole.start && c < whole.end
            }
        }) || (!selected.is_empty()
            && selected.start < whole.end
            && selected.end > whole.start);
        for b in &mut styles[body.clone()] {
            // Inner spans close first. Keep their color when the outer span closes.
            if style <= 255 || *b <= 255 {
                *b |= style;
            }
        }
        for part in [whole.start..body.start, body.end..whole.end] {
            if show {
                styles[part].fill(MARK);
            } else {
                hide[part].fill(true);
            }
        }
    };
    let mut spans = Vec::new();
    for (event, r) in Parser::new_ext(src, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH)
        .into_offset_iter()
    {
        let token = &src[r.clone()];
        let (n, style) = match event {
            Event::InlineHtml(_) => {
                if let Some(index) = color_index(token) {
                    spans.push((r, index));
                } else if token == "</span>"
                    && let Some((open, index)) = spans.pop()
                {
                    delimit(
                        open.start..r.end,
                        open.end..r.start,
                        ((index + 1) as u16) << 8,
                        false,
                    );
                }
                continue;
            }
            Event::Start(Tag::Strong) => (2, BOLD),
            // A half-typed closing pair otherwise turns "**x*" into "*" + italic x.
            Event::Start(Tag::Emphasis)
                if caret == Some(r.end)
                    && r.start > 0
                    && src.as_bytes()[r.start - 1] == src.as_bytes()[r.start] =>
            {
                continue;
            }
            Event::Start(Tag::Emphasis) => (1, ITALIC),
            Event::Start(Tag::Strikethrough) => {
                (if token.starts_with("~~") { 2 } else { 1 }, STRIKE)
            }
            Event::Code(_) => (token.bytes().take_while(|b| *b == 96).count(), CODE),
            Event::Start(Tag::Heading { level, .. }) => {
                let n = token.bytes().take_while(|b| *b == b'#').count();
                if n > 0 && token[n..].starts_with([' ', '\t']) {
                    if r.start == 0 && r.end == src.len() {
                        view.heading = level as u8;
                    }
                    delimit(r.clone(), r.start + n + 1..r.end, BOLD, true);
                }
                continue;
            }
            Event::Start(Tag::Link { .. }) if token.starts_with('[') && token.ends_with(')') => {
                if let Some(end) = label_end(token) {
                    delimit(r.clone(), r.start + 1..r.start + end, LINK, false);
                }
                continue;
            }
            _ => continue,
        };
        if n > 0 && r.len() >= 2 * n {
            delimit(r.clone(), r.start + n..r.end - n, style, false);
        }
    }
    for (range, flag) in [(selected, SELECT), (marked.unwrap_or_default(), IME)] {
        if let Some(part) = styles.get_mut(range) {
            for b in part {
                *b |= flag;
            }
        }
    }
    let mut i = 0;
    while i < src.len() {
        let start = i;
        let flags = styles[i];
        i += 1;
        while i < src.len() && styles[i] == flags && hide[i] == hide[start] {
            i += 1;
        }
        if hide[start] {
            continue;
        }
        let out = view.text.len();
        view.text.push_str(&src[start..i]);
        view.segments.push((start..i, out));
        if flags != 0 {
            view.runs.push((out..view.text.len(), flags));
        }
    }
    view
}
