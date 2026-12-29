use pulldown_cmark::{Event, Parser, Tag};
pub(crate) fn gap(src: &str) -> Option<std::ops::Range<usize>> {
    let mut images = Parser::new(src)
        .into_offset_iter()
        .filter_map(|(ev, r)| matches!(ev, Event::Start(Tag::Image { .. })).then_some(r));
    let a = images.next()?;
    let b = images.next()?;
    let gap = a.end..b.start;
    (images.next().is_none()
        && a.start == 0
        && src[b.end..].trim().is_empty()
        && src.get(gap.clone())?.trim().is_empty())
    .then_some(gap)
}

#[test]
fn image_gap_only_changes_whitespace() {
    let left = "![甲|240:right](a.png \"原图\")";
    let right = "![乙](b.png)";
    let src = format!("{left}\r\n\r\n{right}");
    assert_eq!(gap(&src), Some(left.len()..left.len() + 4));
    assert_eq!(
        gap(&format!("{left}  {right}")),
        Some(left.len()..left.len() + 2)
    );
    assert!(gap(&format!("{left} 标题 {right}")).is_none());
    assert!(gap(&format!("{left} {right} 文字")).is_none());
}
