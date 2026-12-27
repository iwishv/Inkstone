use super::*;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
const MAX: usize = 2 * 1024 * 1024;

#[cfg(target_os = "macos")]
fn html() -> Option<String> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML};
    let board = NSPasteboard::generalPasteboard();
    board
        .stringForType(unsafe { NSPasteboardTypeHTML })
        .map(|s| s.to_string())
}

#[cfg(windows)]
fn html() -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        let format = RegisterClipboardFormatA(c"HTML Format".as_ptr().cast());
        if format == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let data = GetClipboardData(format);
        let mut out = None;
        if !data.is_null() {
            let len = GlobalSize(data);
            if len > 0 && len <= MAX {
                let ptr = GlobalLock(data);
                if !ptr.is_null() {
                    out = std::str::from_utf8(std::slice::from_raw_parts(ptr.cast::<u8>(), len))
                        .ok()
                        .map(|t| t.trim_end_matches('\0').to_string());
                    GlobalUnlock(data);
                }
            }
        }
        CloseClipboard();
        out
    }
}
#[cfg(target_os = "linux")]
fn html() -> Option<String> {
    use std::process::Command;
    let mut c = Command::new("timeout");
    c.args(["-k", "0.1", "0.3"]);
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        c.args(["wl-paste", "--no-newline", "--type", "text/html"]);
    } else {
        c.args(["xclip", "-selection", "clipboard", "-o", "-t", "text/html"]);
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn cell(t: &str) -> String {
    t.trim()
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace("\r\n", "\n")
        .replace(['\r', '\n'], "<br>")
}
fn tsv(t: &str) -> Option<Vec<Vec<String>>> {
    if t.len() > MAX || !t.contains('\t') {
        return None;
    }
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = t.trim_end_matches(['\r', '\n']).chars().peekable();
    let mut count = 0;
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted || field.is_empty() => quoted = !quoted,
            '\t' | '\n' if !quoted => {
                row.push(cell(&field));
                field.clear();
                count += 1;
                if count > 50000 {
                    return None;
                }
                if c == '\n' {
                    rows.push(std::mem::take(&mut row));
                }
            }
            _ => field.push(c),
        }
    }
    row.push(cell(&field));
    rows.push(row);
    (!quoted && rows[0].len() > 1 && rows.iter().all(|r| r.len() == rows[0].len())).then_some(rows)
}
fn table(rows: &[Vec<String>]) -> Option<String> {
    let n = rows.first()?.len();
    if n == 0 || rows.iter().any(|r| r.len() != n) {
        return None;
    }
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        out.push(format!("| {} |", r.join(" | ")));
        if i == 0 {
            out.push(format!("| {} |", vec!["---"; n].join(" | ")));
        }
    }
    Some(out.join("\n"))
}
fn walk(node: &Handle, depth: usize) -> Option<String> {
    if depth > 64 {
        return None;
    }
    let (tag, attrs) = match &node.data {
        NodeData::Text { contents } => {
            return Some(contents.borrow().to_string().replace('\u{a0}', " "));
        }
        NodeData::Element { name, attrs, .. } => (name.local.as_ref(), Some(attrs)),
        NodeData::Document => ("", None),
        _ => return Some(String::new()),
    };
    if matches!(
        tag,
        "head" | "script" | "style" | "noscript" | "iframe" | "object" | "svg"
    ) {
        return Some(String::new());
    }
    let attr = |key: &str| {
        attrs
            .and_then(|a| {
                a.borrow()
                    .iter()
                    .find(|v| v.name.local.as_ref() == key)
                    .map(|v| v.value.to_string())
            })
            .unwrap_or_default()
    };
    if matches!(tag, "ol" | "ul") {
        let mut n = attr("start").parse::<u32>().unwrap_or(1);
        let mut lines = Vec::new();
        for child in node.children.borrow().iter() {
            if !matches!(&child.data,NodeData::Element{name,..} if name.local.as_ref()=="li") {
                continue;
            }
            let item = walk(child, depth + 1)?;
            let prefix = if tag == "ol" {
                format!("{n}. ")
            } else {
                "- ".to_owned()
            };
            let indent = " ".repeat(prefix.len());
            let mut content = item.trim().lines().filter(|s| !s.trim().is_empty());
            lines.push(format!("{prefix}{}", content.next().unwrap_or_default()));
            lines.extend(content.map(|s| format!("{indent}{s}")));
            n = n.saturating_add(1);
        }
        return Some(format!("\n\n{}\n\n", lines.join("\n")));
    }
    let mut inner = String::new();
    for c in node.children.borrow().iter() {
        let value = walk(c, depth + 1)?;
        if matches!(tag, "tr" | "thead" | "tbody" | "tfoot" | "table")
            && matches!(c.data, NodeData::Text { .. })
            && value.trim().is_empty()
        {
            continue;
        }
        inner.push_str(&value);
        if inner.len() > MAX {
            return None;
        }
    }
    let t = inner.trim();
    let url = |u: &str| {
        (u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:"))
            && !u.contains(['\n', '\r', '<', '>'])
    };
    Some(match tag {
        "br" => "  \n".into(),
        "p" if attr("class").starts_with("MsoHeading") => {
            let level = attr("class")
                .trim_start_matches("MsoHeading")
                .parse::<usize>()
                .unwrap_or(1)
                .clamp(1, 6);
            format!("\n\n{} {t}\n\n", "#".repeat(level))
        }
        "p" if attr("style").contains("mso-list:") || attr("class").starts_with("MsoList") => {
            let level = attr("style")
                .split_once("level")
                .and_then(|(_, s)| {
                    s.split_whitespace()
                        .next()?
                        .trim_end_matches(';')
                        .parse::<usize>()
                        .ok()
                })
                .unwrap_or(1)
                .clamp(1, 9);
            let indent = "    ".repeat(level - 1);
            let marker = t.split_whitespace().next().unwrap_or_default();
            if marker.ends_with(['.', ')']) && marker[..marker.len() - 1].parse::<u32>().is_ok() {
                format!("\n{indent}{marker} {}", t[marker.len()..].trim_start())
            } else {
                let body = t.trim_start_matches(['•', '·', '▪', '◦', '-']).trim_start();
                format!("\n{indent}- {body}")
            }
        }
        "p" | "div" => format!("\n\n{t}\n\n"),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => format!(
            "\n\n{} {t}\n\n",
            "#".repeat((tag.as_bytes()[1] - b'0') as usize)
        ),
        "span" => {
            let css = attr("style").to_ascii_lowercase().replace(' ', "");
            let mut value = t.to_owned();
            if css.contains("font-weight:bold") || css.contains("font-weight:700") {
                value = format!("**{value}**");
            }
            if css.contains("font-style:italic") {
                value = format!("*{value}*");
            }
            if value == t { inner } else { value }
        }
        "strong" | "b" => format!("**{t}**"),
        "em" | "i" => format!("*{t}*"),
        "s" | "del" => format!("~~{t}~~"),
        "li" => t.to_owned(),
        "blockquote" => format!("\n\n> {}\n\n", t.replace('\n', "\n> ")),
        "code" => format!("`{t}`"),
        "a" | "img" => {
            let image = tag == "img";
            let u = attr(if image { "src" } else { "href" });
            let label = if image { attr("alt") } else { t.to_owned() };
            if url(&u) {
                format!(
                    "{}[{}](<{}>)",
                    if image { "!" } else { "" },
                    label.replace(']', "\\]"),
                    u
                )
            } else {
                label
            }
        }
        "td" | "th" => format!("{}\t", cell(t)),
        "tr" => format!(
            "{}\n",
            inner
                .trim_end_matches([' ', '\r', '\n'])
                .strip_suffix('\t')?
        ),
        "table" => {
            let rows: Vec<Vec<_>> = inner
                .lines()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.split('\t').map(|c| c.trim().to_owned()).collect())
                .collect();
            format!("\n\n{}\n\n", table(&rows)?)
        }
        _ => inner,
    })
}
fn convert(html: &str) -> Option<String> {
    if html.len() > MAX || html.matches('<').count() > 15000 {
        return None;
    }
    let fragment = html
        .split_once("<!--StartFragment-->")
        .and_then(|(_, s)| s.split_once("<!--EndFragment-->"))
        .map_or(html, |(s, _)| s);
    let dom = parse_document(RcDom::default(), Default::default()).one(fragment);
    let content = walk(&dom.document, 0)?;
    let out = content
        .split("\n\n")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    (!out.is_empty()).then_some(out)
}
impl Editor {
    pub(super) fn paste_rich(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.raw || self.pending {
            return false;
        }
        let plain = cx
            .read_from_clipboard()
            .and_then(|i| i.text())
            .unwrap_or_default();
        let data = tsv(&plain);
        if let Some(rows) = &data
            && self.grid_paste(rows, w, cx)
        {
            return true;
        }
        if self.live.as_ref().is_some_and(|l| l.part.is_some()) {
            return false;
        }
        let Some(md) = data
            .as_deref()
            .and_then(table)
            .or_else(|| convert(&html()?))
        else {
            return false;
        };
        let block = data.is_some()
            || md.contains('\n')
            || md.starts_with(['#', '>'])
            || md.starts_with("| ")
            || crate::editor::smart::is_list_item(&md);
        if md == plain && !block {
            return false;
        }
        let doc = self.snapshot(cx);
        let range = self.selection_range().unwrap_or(doc.len()..doc.len());
        let mut insert = md.replace('\n', self.newline);
        if block {
            let gap = self.newline.repeat(2);
            if range.start > 0 && !doc[..range.start].ends_with(&gap) {
                insert.insert_str(0, &gap);
            }
            if range.end < doc.len() && !doc[range.end..].starts_with(&gap) {
                insert.push_str(&gap);
            }
        }
        self.splice_doc(range, &insert, w, cx);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::{convert, table, tsv};
    #[test]
    fn paste_word_and_nested_web_list() {
        assert_eq!(convert(r#"<p class="MsoHeading2">标题</p><p style="mso-list:l0 level1 lfo1"><span style="mso-list:Ignore">1.&nbsp;</span>甲</p><p style="mso-list:l0 level1 lfo1">2. 乙</p>"#).unwrap(), "## 标题\n\n1. 甲\n2. 乙");
        assert_eq!(
            convert("<ol start='3'><li>甲<ul><li>子项</li></ul></li><li>乙</li></ol>").unwrap(),
            "3. 甲\n   - 子项\n4. 乙"
        );
    }
    #[test]
    fn excel() {
        let rows = tsv("姓名\t值\r\n甲\t\"a|b\nc\"\r\n").unwrap();
        assert_eq!(
            table(&rows).unwrap(),
            "| 姓名 | 值 |\n| --- | --- |\n| 甲 | a\\|b<br>c |"
        );
        assert!(tsv("x\ty\nz").is_none());
    }
    #[test]
    fn rich_fragment() {
        let s=convert("<h2>标题</h2><p><strong>粗体</strong><a href='https://a.test'>地址</a><img src='https://a.test/a.png'></p><script>bad</script><table><tr><td>a</td><td>b</td></tr></table>").unwrap();
        assert!(
            s.contains("## 标题")
                && s.contains("**粗体**")
                && s.contains("[地址](<https://a.test>)")
                && s.contains("![](<https://a.test/a.png>)")
                && s.contains("| a | b |")
                && !s.contains("bad"),
            "{s}"
        );
    }
}
