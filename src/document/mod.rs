use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
#[path = "inline.rs"]
pub mod inline;
#[path = "pair.rs"]
pub(crate) mod pair;
#[path = "tex.rs"]
pub mod tex;

pub fn cell_input(prefix: &str, input: &str) -> String {
    let mut out = String::new();
    let mut escape = prefix.bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1;
    for c in input.replace("\r\n", "\n").chars() {
        if c == '|' && !escape {
            out.push('\\');
        }
        if matches!(c, '\r' | '\n') {
            out.push_str("<br>");
        } else {
            out.push(c);
        }
        escape = c == '\\' && !escape;
    }
    out
}

#[derive(Debug)]
pub struct Field {
    pub source: Range<usize>,
    pub bullet: Option<String>,
    pub level: usize,
    pub task: Option<usize>,
    pub editable: bool,
}

fn item(doc: &str, range: Range<usize>, level: usize) -> Field {
    let token = &doc[range.clone()];
    let n = token.find(char::is_whitespace).unwrap_or(token.len());
    let mut start = range.start + n;
    while start < range.end && matches!(doc.as_bytes()[start], b' ' | b'\t') {
        start += 1;
    }
    let task = matches!(doc[start..range.end].get(..3), Some("[ ]" | "[x]" | "[X]"))
        && doc[start + 3..range.end].starts_with([' ', '\t']);
    Field {
        source: (start + if task { 4 } else { 0 })..range.end,
        bullet: Some(token[..n].to_owned()),
        level,
        task: task.then_some(start + 1),
        editable: true,
    }
}

pub(crate) const JOIN: &str = "<!--moyink:join-->";

#[derive(Default, Debug)]
pub struct Block {
    pub fields: Vec<Field>,
    pub inline: Option<std::rc::Rc<inline::Projection>>,
    pub images: Vec<String>,
    pub sizes: Vec<Option<ImageSize>>,
    pub maths: Vec<(Range<usize>, String, bool)>,
    pub math_sources: Vec<Range<usize>>,
    pub references: Vec<(Range<usize>, String)>,
    pub ref_sources: Vec<(Range<usize>, String)>,
    pub source: Range<usize>,
    pub text: String,
    pub heading: u8,
    pub code: bool,
    pub formula: bool,
    pub equation: Option<Vec<tex::Atom>>,
    pub centered: bool,
    pub paired: bool,
    pub joined: std::collections::BTreeSet<usize>,
    pub rows: Vec<Vec<Range<usize>>>,
    pub table_widths: std::cell::OnceCell<std::rc::Rc<std::cell::RefCell<Vec<f32>>>>,
    pub align: Vec<pulldown_cmark::Alignment>,
    pub spans: Vec<(Range<usize>, bool, bool)>,
}

#[derive(Debug)]
pub struct ImageSize {
    pub width: Option<u32>,
    pub align: pulldown_cmark::Alignment,
    pub marker: Range<usize>,
}

impl ImageSize {
    pub fn suffix(width: Option<u32>, align: pulldown_cmark::Alignment, table: bool) -> String {
        use pulldown_cmark::Alignment::*;
        let side = match align {
            Left => ":left",
            Right => ":right",
            _ => "",
        };
        if width.is_none() && side.is_empty() {
            return String::new();
        }
        let pipe = if table { "\\|" } else { "|" };
        let value = width.map_or_else(|| "auto".to_owned(), |n| n.to_string());
        format!("{pipe}{value}{side}")
    }
}

// Markdown image labels can end in |320. Keep the destination and title untouched.
fn image_size(doc: &str, range: Range<usize>) -> Option<ImageSize> {
    let start = range.start + 2;
    let mut escaped = false;
    let mut level = 0;
    for (i, c) in doc.get(start..range.end)?.char_indices() {
        if !escaped {
            match c {
                '[' => level += 1,
                ']' if level == 0 => {
                    let end = start + i;
                    let mut size = ImageSize {
                        width: None,
                        align: pulldown_cmark::Alignment::Center,
                        marker: end..end,
                    };
                    if let Some((name, value)) = doc[start..end].rsplit_once('|') {
                        use pulldown_cmark::Alignment::*;
                        let (value, align) = match value.split_once(':') {
                            Some((n, "left")) => (n, Left),
                            Some((n, "right")) => (n, Right),
                            _ => (value, Center),
                        };
                        let width = value
                            .parse::<u32>()
                            .ok()
                            .filter(|n| (1..=10000).contains(n));
                        if width.is_some() || (value == "auto" && align != Center) {
                            size.width = width;
                            size.align = align;
                            size.marker.start = start + name.trim_end_matches('\\').len();
                        }
                    }
                    return Some(size);
                }
                ']' => level -= 1,
                _ => {}
            }
        }
        escaped = c == '\\' && !escaped;
    }
    None
}

fn line_break(tag: &str) -> bool {
    ["<br>", "<br/>", "<br />"]
        .iter()
        .any(|v| tag.eq_ignore_ascii_case(v))
}

#[derive(Default)]
struct HtmlStyle {
    bold: usize,
    italic: usize,
    sup: usize,
    sub: usize,
}

impl HtmlStyle {
    fn tag(&mut self, tag: &str) -> bool {
        let name = tag
            .trim_start_matches('/')
            .split_ascii_whitespace()
            .next()
            .unwrap_or("");
        let depth = match name.to_ascii_lowercase().as_str() {
            "b" | "strong" => &mut self.bold,
            "i" | "em" => &mut self.italic,
            "sup" => &mut self.sup,
            "sub" => &mut self.sub,
            _ => return false,
        };
        if tag.starts_with('/') {
            *depth = depth.saturating_sub(1);
        } else if !tag.ends_with('/') {
            *depth += 1;
        }
        true
    }

    fn push(&self, out: &mut String, text: &str) {
        let (alphabet, glyphs) = if self.sup > 0 {
            (
                "0123456789+-=()abcdefghijklmnoprstuvwxyz",
                "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻ",
            )
        } else if self.sub > 0 {
            (
                "0123456789+-=()aehijklmnoprstuvx",
                "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ",
            )
        } else {
            out.push_str(text);
            return;
        };
        out.extend(text.chars().map(|c| {
            alphabet
                .find(c)
                .and_then(|i| glyphs.chars().nth(i))
                .unwrap_or(c)
        }));
    }
}

fn decode_entities(text: &str) -> String {
    text.replace("&emsp;", "\u{2003}")
        .replace("&ensp;", "\u{2002}")
        .replace("&nbsp;", "\u{a0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// Read only src, not srcset, data-src, or text inside another attribute.
fn image_src(tag: &str) -> Option<String> {
    let (name, mut attrs) = tag.split_once(char::is_whitespace)?;
    if !name.eq_ignore_ascii_case("img") {
        return None;
    }
    loop {
        attrs = attrs.trim_start();
        let end = attrs.find(|c: char| c == '=' || c.is_whitespace())?;
        let key = &attrs[..end];
        attrs = attrs[end..].trim_start();
        let Some(value) = attrs.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let raw;
        if let Some(q @ ('\'' | '"')) = value.chars().next() {
            (raw, attrs) = value[1..].split_once(q)?;
        } else {
            (raw, attrs) = value.split_at(value.find(char::is_whitespace).unwrap_or(value.len()));
        }
        if key.eq_ignore_ascii_case("src") {
            let url = raw.trim();
            return (!url.is_empty()).then(|| decode_entities(url));
        }
    }
}
// Interpret only simple paragraph markup. No HTML execution or resource loading.
fn html_paragraph(block: &mut Block) {
    let text = block.text.trim();
    let Some((head, body)) = text.split_once('>') else {
        return;
    };
    let tag = head.to_ascii_lowercase();
    if body.trim().is_empty()
        && let Some(src) = image_src(&head[1..])
    {
        block.images.push(src);
        block.sizes.push(None);
        block.text.clear();
        return;
    }
    let attrs = match tag.split_once(char::is_whitespace) {
        Some(("<p", attrs)) => attrs.split_whitespace().collect::<String>(),
        None if tag == "<p" => String::new(),
        _ => return,
    };
    let centered = matches!(
        attrs.as_str(),
        "align=\"center\"" | "align='center'" | "align=center"
    );
    if !centered && !attrs.is_empty() {
        return;
    }
    let Some((body, end)) = body.rsplit_once('<') else {
        return;
    };
    if !end.eq_ignore_ascii_case("/p>") {
        return;
    }
    let mut result = String::new();
    let mut style = HtmlStyle::default();
    let mut rest = body.trim_matches(|c: char| c.is_ascii_whitespace());
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('<')
            && after
                .trim_start_matches('/')
                .starts_with(|c: char| c.is_ascii_alphabetic())
            && let Some((tag, next)) = after.split_once('>')
            && !tag.contains('<')
        {
            if let Some(src) = image_src(tag) {
                block.images.push(src);
                block.sizes.push(None);
                rest = next;
            } else if tag
                .trim_end_matches('/')
                .trim_end()
                .eq_ignore_ascii_case("br")
            {
                result.push('\n');
                rest = next.trim_start_matches(|c: char| c.is_ascii_whitespace());
            } else {
                // Unsupported wrappers are transparent; never run HTML or fetch resources.
                style.tag(tag);
                rest = next;
            }
            continue;
        }
        let first = rest.chars().next().unwrap().len_utf8();
        let end = rest[first..].find('<').map_or(rest.len(), |i| first + i);
        let start = result.len();
        style.push(&mut result, &decode_entities(&rest[..end]));
        if style.bold > 0 || style.italic > 0 {
            block
                .spans
                .push((start..result.len(), style.bold > 0, style.italic > 0));
        }
        rest = &rest[end..];
    }
    if !block.images.is_empty() && result.trim().is_empty() {
        result.clear();
    }
    block.centered = centered;
    block.text = result;
}

// Offsets always refer to the original UTF-8 document, not rendered text.
pub fn blocks(doc: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut depth = 0;
    let mut block = Block::default();
    let mut html = HtmlStyle::default();
    let (mut bold, mut italic) = (0, 0);
    let mut cell = 0;
    let mut after_br = false;
    let mut quotes = 0;
    let mut lists = 0usize;
    let mut row_end = 0;
    for (event, range) in
        Parser::new_ext(doc, Options::ENABLE_MATH | Options::ENABLE_TABLES).into_offset_iter()
    {
        if depth == 0 {
            match event {
                Event::Start(Tag::BlockQuote(_)) => {
                    quotes += 1;
                    continue;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    quotes -= 1;
                    continue;
                }
                _ => {}
            }
            html = HtmlStyle::default();
            block = Block {
                source: range.clone(),
                ..Default::default()
            };
            if quotes > 0 {
                let line = doc[..range.start].rfind('\n').map_or(0, |i| i + 1);
                if doc[line..range.start]
                    .trim_matches(['>', ' ', '\t'])
                    .is_empty()
                {
                    block.source.start = line;
                }
            }
        }
        let mut piece = String::new();
        let skip_break = std::mem::take(&mut after_br);
        match event {
            Event::Start(tag) => {
                depth += 1;
                match tag {
                    Tag::Image { dest_url, .. } => {
                        block.images.push(dest_url.into_string());
                        block.sizes.push(image_size(doc, range.clone()));
                    }
                    Tag::Table(align) if depth == 1 => block.align = align,
                    Tag::TableHead | Tag::TableRow if !block.align.is_empty() => {
                        row_end = range.end;
                        block.rows.push(Vec::new())
                    }
                    Tag::TableCell => {
                        cell = block.text.len();
                        if !block.align.is_empty() {
                            let raw = &doc[range.clone()];
                            let mut start = range.end - raw.trim_start().len();
                            let end = start + raw.trim().len();
                            let p = block.fields.len();
                            if p % block.align.len() != 0 && raw.trim_start().starts_with(JOIN) {
                                block.joined.insert(p);
                                start += JOIN.len();
                            }
                            block.fields.push(Field {
                                source: start..end,
                                bullet: None,
                                level: 0,
                                task: None,
                                editable: range.start < row_end,
                            });
                        }
                    }
                    Tag::List(_) => lists += 1,
                    Tag::Heading { level, .. } => block.heading = level as u8,
                    Tag::CodeBlock(_) => block.code = true,
                    Tag::Strong => bold += 1,
                    Tag::Emphasis => italic += 1,
                    Tag::Item => {
                        if lists > 0 && block.align.is_empty() && !block.code {
                            if let Some(last) = block.fields.last_mut() {
                                last.source.end = last.source.end.min(range.start);
                            }
                            block.fields.push(item(doc, range.clone(), lists - 1));
                        }
                        piece.push_str("• ")
                    }
                    _ => {}
                }
            }
            Event::End(tag) => {
                depth -= 1;
                match tag {
                    TagEnd::HtmlBlock if depth == 0 => html_paragraph(&mut block),
                    TagEnd::Strong => bold -= 1,
                    TagEnd::List(_) => lists = lists.saturating_sub(1),
                    TagEnd::TableCell => {
                        if let Some(row) = block.rows.last_mut() {
                            row.push(cell..block.text.len());
                        }
                        block.text.push('\t');
                    }
                    TagEnd::TableHead | TagEnd::TableRow => block.text.push('\n'),
                    TagEnd::Emphasis => italic -= 1,
                    TagEnd::Item => piece.push('\n'),
                    _ => {}
                }
            }
            Event::InlineHtml(t) if line_break(&t) => {
                piece.push('\n');
                after_br = true;
            }
            Event::SoftBreak if skip_break => {}
            Event::Text(t) if !block.code && t.contains("ref{") => {
                for (start, _) in t.match_indices('\\') {
                    let caption = t[start..].starts_with(r"\ref{");
                    if !caption && !t[start..].starts_with(r"\eqref{") {
                        continue;
                    }
                    let from = start + if caption { 5 } else { 7 };
                    if let Some((key, _)) = t[from..].split_once('}')
                        && (!caption || key.starts_with("fig:") || key.starts_with("tab:"))
                        && !key.is_empty()
                        && !key.contains(['{', '\n'])
                        && !doc
                            .get(..range.start + start)
                            .is_some_and(|before| before.ends_with('\\'))
                    {
                        let offset = block.text.len();
                        if caption {
                            let span = range.start + start..range.start + from + key.len() + 1;
                            if doc.get(span.clone()) == t.get(start..from + key.len() + 1) {
                                block.ref_sources.push((span, key.to_owned()));
                            }
                        }
                        block
                            .references
                            .push((offset + start..offset + from + key.len() + 1, key.into()));
                    }
                }
                piece.push_str(&t);
            }
            Event::InlineHtml(t)
                if t.as_ref() == JOIN
                    && block
                        .fields
                        .last()
                        .is_some_and(|f| f.source.start == range.end) => {}
            Event::InlineHtml(t) if html.tag(t.trim_start_matches('<').trim_end_matches('>')) => {}
            Event::InlineHtml(t) => {
                if let Some(src) = image_src(t.trim_start_matches('<').trim_end_matches('>')) {
                    block.images.push(src);
                    block.sizes.push(None);
                } else {
                    piece.push_str(&t);
                }
            }
            Event::Text(t) => html.push(&mut piece, &t),
            Event::Code(t) | Event::Html(t) => piece.push_str(&t),
            Event::HardBreak | Event::SoftBreak => piece.push('\n'),
            Event::InlineMath(t) => {
                block.math_sources.push(range.clone());
                piece = math(&t);
                block.maths.push((
                    block.text.len()..block.text.len() + piece.len(),
                    t.trim().to_owned(),
                    false,
                ));
            }
            Event::DisplayMath(t) => {
                block.math_sources.push(range.clone());
                block.formula = block.text.is_empty();
                let parsed = tex::parse(&t);
                piece = parsed
                    .as_deref()
                    .map(tex::plain)
                    .unwrap_or_else(|| t.to_string());
                if block.formula {
                    block.equation = parsed;
                }
                block.maths.push((
                    block.text.len()..block.text.len() + piece.len(),
                    t.trim().to_owned(),
                    true,
                ));
            }
            Event::Rule => piece.push_str("────────────"),
            _ => {}
        }
        if let Some(Some(size)) = block.sizes.last()
            && !size.marker.is_empty()
            && range.start < size.marker.end
            && range.end > size.marker.start
            && !piece.is_empty()
        {
            if range.start >= size.marker.start {
                piece.clear();
            } else if let Some((label, _)) = piece.rsplit_once('|') {
                piece.truncate(label.len());
            }
        }
        let start = block.text.len();
        if start > 0 && !piece.is_empty() {
            block.equation = None;
            block.formula = false;
        }
        block.text.push_str(&piece);
        if !piece.is_empty() && (bold > 0 || italic > 0 || html.bold > 0 || html.italic > 0) {
            block.spans.push((
                start..block.text.len(),
                bold > 0 || html.bold > 0,
                italic > 0 || html.italic > 0,
            ));
        }
        if depth == 0 {
            let end = block.source.end.max(range.end);
            block.source.end = block.source.start
                + doc[block.source.start..end]
                    .trim_end_matches(['\r', '\n'])
                    .len();
            if block.code && block.text.ends_with('\n') {
                block.text.pop();
            }
            blocks.push(std::mem::take(&mut block));
        }
    }
    if blocks.is_empty() {
        blocks.push(Block {
            source: 0..doc.len(),
            ..Default::default()
        });
    }
    for block in &mut blocks {
        for f in &mut block.fields {
            if f.bullet.is_some() {
                let tail = &doc[f.source.clone()];
                f.source.end =
                    f.source.start + tail.trim_end_matches(['\r', '\n', ' ', '\t']).len();
            }
            f.editable &= f.source.start >= block.source.start && f.source.end <= block.source.end;
        }
        let s = &doc[block.source.clone()];
        if block.images.len() == 2 && block.sizes.iter().all(Option::is_some) {
            block.paired = pair::gap(s).is_some_and(|r| !s[r].contains(['\r', '\n']));
        }
        if block.maths.is_empty()
            && block.images.is_empty()
            && block.rows.is_empty()
            && !block.code
            && !block.centered
            && (!s.contains('<')
                || (s.contains("<span style=\"color:")
                    && s.split('<').skip(1).all(|part| {
                        part.starts_with("/span>")
                            || inline::COLORS
                                .iter()
                                .any(|color| part.starts_with(&inline::color_tag(color)[1..]))
                    })))
            && !s.starts_with('>')
            && (s.is_empty()
                || matches!(
                    Parser::new(s).next(),
                    Some(Event::Start(Tag::Paragraph | Tag::Heading { .. }))
                ))
        {
            block.inline = Some(std::rc::Rc::new(inline::project(s, None, 0..0, None)));
        }
    }
    blocks
}

fn math(input: &str) -> String {
    tex::parse(input)
        .as_deref()
        .map(tex::plain)
        .unwrap_or_else(|| input.to_string())
}
pub fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    save_checked(path, text, None)
}

pub fn save_checked(
    path: &std::path::Path,
    text: &str,
    baseline: Option<&str>,
) -> std::io::Result<()> {
    use std::{fs, io::Write};
    let target = if path.exists() {
        path.canonicalize()?
    } else {
        path.to_owned()
    };
    let tmp = target.with_file_name(format!(
        ".moyink-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    let result = (|| {
        file.write_all(text.as_bytes())?;
        if let Ok(meta) = fs::metadata(&target) {
            file.set_permissions(meta.permissions())?;
        }
        file.sync_all()?;
        if let Some(expected) = baseline {
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_file()
                || meta.permissions().readonly()
                || path.canonicalize()? != target
                || fs::read_to_string(path)? != expected
            {
                return Err(std::io::Error::other("原文件已更改或不可写"));
            }
        }
        drop(file);
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_figure() {
        assert_eq!(blocks("<p><img src='a'></p>")[0].images, ["a"]);
        let url = "https://ar5iv.labs.arxiv.org/html/2301.10241/assets/x1.png";
        let doc = format!(r#"<p align="center"><img src="{url}"></p>"#);
        let b = &blocks(&doc)[0];
        assert!(b.centered);
        assert_eq!(b.images, [url]);
        assert_eq!(b.sizes.len(), 1);
        assert_eq!(&doc[b.source.clone()], doc);
        let pair = blocks(
            r#"<p align="center"><IMG alt="not src='bad'" data-src="bad" SRC = "a.png"/> &emsp; <img src='b.png'></p>"#,
        );
        assert_eq!(pair[0].images, ["a.png", "b.png"]);
        assert!(pair[0].text.is_empty());
        assert!(blocks("~~~html\n<img src='a'>\n~~~")[0].images.is_empty());
        assert_eq!(blocks("<img src=\"a.png\">")[0].images, ["a.png"]);
    }
    #[test]
    fn author_markup_survives_nested_tags() {
        let doc = "<p align=\"center\">\r\nSara<sup>*</sup> &emsp; 李<sup>12</sup><br>\r\n<strong>甲<em>乙</em></strong> <custom>H<sub>2</sub>O</custom><br><br>同等贡献\r\n</p>";
        let b = &blocks(doc)[0];
        assert_eq!(b.text, "Sara* \u{2003} 李¹²\n甲乙 H₂O\n\n同等贡献");
        assert!(b.centered);
        assert_eq!(&doc[b.source.clone()], doc);
        assert!(
            b.spans
                .iter()
                .any(|(r, bold, italic)| *bold && *italic && &b.text[r.clone()] == "乙")
        );
    }
    #[test]
    fn html_inside_markdown() {
        let b = blocks("正文 H<sub>2</sub>O 和 <b>加粗</b> x<sup>2</sup> `<i>代码</i>`");
        assert_eq!(b[0].text, "正文 H₂O 和 加粗 x² <i>代码</i>");
    }
    #[test]
    fn empty_document_remains_editable() {
        for doc in ["", "  \n\n"] {
            let b = blocks(doc);
            assert_eq!(b.len(), 1);
            assert_eq!(b[0].source, 0..doc.len());
        }
    }
    #[test]
    fn nested_spans_and_emoji() {
        let doc = "🌱\n\n**重点 *里面* 📖**\n\n结尾";
        let b = blocks(doc);
        assert_eq!(&doc[b[1].source.clone()], "**重点 *里面* 📖**");
        assert!(
            b[1].spans
                .iter()
                .any(|(r, bold, italic)| *bold && *italic && &b[1].text[r.clone()] == "里面")
        );
        assert_eq!(&doc[b[2].source.clone()], "结尾");
    }
    #[test]
    fn save_roundtrip() {
        let p = std::env::temp_dir().join(format!("moyink-test-{}.md", std::process::id()));
        let initial = std::fs::File::create_new(&p).unwrap();
        drop(initial);
        let text = "# 测试\r\n\r\n**文字** $x^2$\n";
        save(&p, text).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn utf8() {
        let mut s = "# 墨页\r\n\r\n**中文** 和 *斜体*\r\n".to_string();
        let b = blocks(&s);
        assert_eq!(b[0].heading, 1);
        assert_eq!(b[1].text, "中文 和 斜体");
        assert_eq!(b[1].spans.len(), 2);
        s.replace_range(b[1].source.clone(), "替换");
        assert_eq!(s, "# 墨页\r\n\r\n替换\r\n");
    }
    #[test]
    fn fenced() {
        let b = blocks("~~~rust\n**原文** $x^2$\n~~~\n\n$$E=mc^2$$");
        assert!(b[0].code);
        assert_eq!(b[0].text, "**原文** $x^2$");
        assert_eq!(b[1].text, "E=mc²");
    }
}
