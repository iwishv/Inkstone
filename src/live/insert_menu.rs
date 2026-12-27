// The diamond marks the caret, not literal content.
const BLOCKS: &[(&str, &str, &str)] = &[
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

pub(super) fn options(text: &str, at: usize) -> Option<(usize, Vec<String>)> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let query = text[start..at].strip_prefix('/')?;
    if at != text.len() && !text[at..].starts_with(['\n', '\r']) {
        return None;
    }
    if query.len() > 30
        || text[..start].lines().any(|s| {
            ["~~~", "$$", "\x60\x60\x60"]
                .iter()
                .any(|p| s.trim_start().starts_with(*p))
        })
    {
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
pub(super) fn snippet(label: &str, nl: &str) -> Option<(String, usize)> {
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
        assert_eq!(options("/公式", "/公式".len()).unwrap().1, ["公式"]);
        let (text, at) = snippet("公式", "\r\n").unwrap();
        assert_eq!(&text[..at], "$$\r\n");
        assert!(options("a/b", 3).is_none());
        assert!(options("/etc/path", 4).is_none());
        assert!(options("~~~\n/", 5).is_none());
        assert!(options("/unknown", 8).is_none());
    }
}
