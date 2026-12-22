use inkstone_core::inline::*;

#[test]
fn typing_and_leaving_title() {
    for s in ["*", "**", "**墨", "**墨*"] {
        assert_eq!(project(s, Some(s.len()), 0..0, None).text, s);
    }
    let p = project("**墨**", Some("**墨**".len()), 0..0, None);
    assert_eq!(p.text, "墨");
    assert_eq!(p.runs[0].1, BOLD);
    let title = "## 墨页";
    assert_eq!(project(title, Some(1), 0..0, None).text, title);
    assert_eq!(project(title, Some(title.len()), 0..0, None).text, "墨页");
}
#[test]
fn keep_structured_blocks() {
    let doc =
        "**正文**\n\n| A | B |\n|---|---|\n|1|2|\n\n![](a.png)\n\n$$x$$\n\n~~~\n**code**\n~~~";
    let b = inkstone_core::blocks(doc);
    assert_eq!(b[0].inline.as_ref().unwrap().text, "正文");
    assert!(b[1..].iter().all(|b| b.inline.is_none()));
}
#[test]
fn reveal() {
    let s = "中文 **粗体** 与 *斜体*、";
    assert_eq!(
        project(s, Some(s.find('体').unwrap()), 0..0, None).text,
        "中文 **粗体** 与 斜体、"
    );
    assert_eq!(
        project(s, Some(s.len()), 0..0, None).text,
        "中文 粗体 与 斜体、"
    );
}
#[test]
fn unicode_and_nested() {
    let s = "# 🖋️ **外 *内* 层** 和 [链接](url)";
    let p = project(s, None, 0..0, None);
    assert_eq!(p.text, "🖋️ 外 内 层 和 链接");
    assert_eq!(p.heading, 1);
    for (i, _) in p.text.char_indices() {
        assert_eq!(p.visible(p.source(i)), i);
    }
    assert!(
        p.runs
            .iter()
            .any(|(r, f)| *f == (BOLD | ITALIC) && &p.text[r.clone()] == "内")
    );
}
#[test]
fn code_and_incomplete() {
    assert_eq!(
        project("`**x**` **未完成", None, 0..0, None).text,
        "**x** **未完成"
    );
}
