// The diamond marks the caret, not literal content.
pub(crate) const BLOCKS: &[(&str, &str, &str)] = &[
    ("一级标题", "h1 heading", "# ◇"),
    ("二级标题", "h2 heading", "## ◇"),
    ("三级标题", "h3 heading", "### ◇"),
    ("无序列表", "ul bullet", "- ◇"),
    ("有序列表", "ol numbered", "1. ◇"),
    ("待办", "task todo checkbox", "- [ ] ◇"),
    ("引用", "quote", "> ◇"),
    ("代码块", "code", "~~~◇\n\n~~~"),
    ("公式", "math latex", "$$\n◇\n$$"),
    ("表格", "table", "| ◇ | 列二 |\n| --- | --- |\n|  |  |"),
    ("图片", "image img", "![图片](◇)"),
    ("链接", "link", "[◇](https://)"),
    ("分隔线", "hr divider", "---\n\n◇"),
];

fn fenced(prefix: &str) -> bool {
    let mut fence: Option<&str> = None;
    for line in prefix.lines().map(str::trim) {
        if let Some(open) = fence {
            if let Some(rest) = line.strip_prefix(open)
                && (rest.is_empty() || open != "$$" && rest.chars().all(|c| open.starts_with(c)))
            {
                fence = None;
            }
        } else if line == "$$" {
            fence = Some(line);
        } else if line.starts_with("~~~") || line.starts_with("\x60\x60\x60") {
            let n = line
                .bytes()
                .take_while(|b| *b == line.as_bytes()[0])
                .count();
            fence = Some(&line[..n]);
        }
    }
    fence.is_some()
}
pub(super) fn options(text: &str, at: usize) -> Option<(usize, Vec<String>)> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let query = text[start..at].strip_prefix('/')?;
    if at != text.len() && !text[at..].starts_with(['\n', '\r']) {
        return None;
    }
    if query.len() > 30 || fenced(&text[..start]) {
        return None;
    }
    let q = query.to_ascii_lowercase();
    let items = BLOCKS
        .iter()
        .filter(|(label, keys, _)| {
            label.contains(&q) || keys.split_whitespace().any(|k| k.starts_with(&q))
        })
        .map(|(label, _, _)| label.to_string())
        .collect::<Vec<_>>();
    (!items.is_empty()).then_some((start, items))
}
pub(crate) fn snippet(label: &str, nl: &str) -> Option<(String, usize)> {
    let mut text = BLOCKS
        .iter()
        .find(|(name, _, _)| *name == label)?
        .2
        .replace('\n', nl);
    let pos = text.find('◇')?;
    text.remove(pos);
    Some((text, pos))
}

#[cfg(test)]
mod tests {
    use super::{options, snippet};
    #[test]
    fn filters_and_places_caret() {
        assert_eq!(options("/ta", 3).unwrap().1, ["待办", "表格"]);
        for (q, label, expected) in [
            ("/table", "表格", "|  | 列二 |\n| --- | --- |\n|  |  |"),
            ("/code", "代码块", "~~~\n\n~~~"),
            ("/latex", "公式", "$$\n\n$$"),
        ] {
            assert_eq!(options(q, q.len()).unwrap().1, [label]);
            assert_eq!(snippet(label, "\n").unwrap().0, expected);
        }
        assert_eq!(options("/公式", "/公式".len()).unwrap().1, ["公式"]);
        let (text, at) = snippet("公式", "\r\n").unwrap();
        assert_eq!(&text[..at], "$$\r\n");
        assert!(options("a/b", 3).is_none());
        assert!(options("/etc/path", 4).is_none());
        assert!(options("~~~\n/", 5).is_none());
        assert!(options("/unknown", 8).is_none());
        let after = "~~~rust\nlet x=1;\n~~~\n/img";
        assert_eq!(options(after, after.len()).unwrap().1, ["图片"]);
        assert_eq!(
            snippet("图片", "\n"),
            Some(("![图片]()".into(), "![图片](".len()))
        );
    }
}
