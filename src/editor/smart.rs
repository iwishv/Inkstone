use super::*;
#[cfg(test)]
mod tests {
    use super::{continuation, moved, reorder};
    #[test]
    fn selected_blocks_copy_without_touching_source() {
        let doc = "甲\r\n\r\n乙🌱e\u{301}\r\n\r\n丙";
        let parsed = super::blocks(doc);
        let r = super::drag_range(&parsed, 0, Some(0..3), &Default::default()).unwrap();
        assert_eq!(r, 0..1);
        let r = super::drag_range(&parsed, 1, Some(0..10), &Default::default()).unwrap();
        assert_eq!(r, 0..2);
        let (out, _) = super::duplicate(doc, &parsed, r, 2, "\r\n").unwrap();
        assert_eq!(out, format!("{doc}\r\n\r\n甲\r\n\r\n乙🌱e\u{301}"));
    }
    #[test]
    fn move_numbered_branch() {
        let before = "1. 甲\n2. 乙\n   - [x] 子项\n3. 丙";
        let at = before.find('乙').unwrap();
        let (nested, pos) = super::shift_branch(before, at, false).unwrap();
        assert_eq!(nested, "1. 甲\n   1. 乙\n      - [x] 子项\n2. 丙");
        assert_eq!(
            super::shift_branch(&nested, pos, true).unwrap(),
            (before.into(), at)
        );
    }
    #[test]
    fn move_section_and_rich_blocks() {
        let doc = "# A\n\n![图](p)\n\n## 子标题\n\n- 一\n- 二\n\n# B\n\n正文";
        let (after, at) = reorder(doc, 0, 4, 5, "\n").unwrap();
        assert_eq!(
            after,
            format!("# B\n\n正文\n\n{}", doc.split("\n\n# B").next().unwrap())
        );
        assert!(after[at..].starts_with("# A"));
        for rich in [
            "|a|b|\n|---|---|\n|1|2|",
            "$x^2$",
            "- a\n- b",
            "~~~rust\nfn main() {}\n~~~",
            "![图片](p)",
        ] {
            let original = format!("正文\n\n{rich}\n");
            let next = moved(&original, 1, 0, "\n").unwrap().0;
            assert_eq!(next, format!("{rich}\n\n正文\n"));
            assert_eq!(moved(&next, 0, 1, "\n").unwrap().0, original);
        }
    }
    #[test]
    fn continue_numbered_tasks() {
        let s = "9. [x] 甲\r\n10. [ ] \r\n10. [x] 乙\r\n\r\n7. 单独一组";
        let pos = s.find("\r\n10. [x]").unwrap();
        let (result, next) = super::renumber(s.into(), pos, false);
        assert_eq!(next, pos);
        assert_eq!(
            result,
            "9. [x] 甲\r\n10. [ ] \r\n11. [x] 乙\r\n\r\n7. 单独一组"
        );
    }
    #[test]
    fn numbered_continuation() {
        let doc = "1. 甲\n2. 新\n   续行\n2. 乙";
        assert_eq!(
            super::renumber(doc.into(), doc.find('新').unwrap(), false).0,
            "1. 甲\n2. 新\n   续行\n3. 乙"
        );
    }
    #[test]
    fn increment_and_reset() {
        assert_eq!(continuation("  9) [x] 完成").unwrap().1, "  10) [ ] ");
        assert!(continuation("2026.07").is_none());
    }
    #[test]
    fn reorder_keeps_markdown() {
        let doc = "第一段\r\n\r\n**第二段**\r\n\r\n末尾\r\n";
        let (next, at) = moved(doc, 0, 2, "\r\n").unwrap();
        assert_eq!(next, "**第二段**\r\n\r\n末尾\r\n\r\n第一段\r\n");
        assert_eq!(&next[at..], "第一段\r\n");
        assert_eq!(moved(&next, 2, 0, "\r\n").unwrap().0, doc);
    }
}
use std::sync::LazyLock;

static ITEM: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^([ \t]*)([-+*]|[0-9]{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?").unwrap()
});

pub(crate) fn is_list_item(line: &str) -> bool {
    ITEM.is_match(line)
}

fn continuation(line: &str) -> Option<(usize, String)> {
    let c = ITEM.captures(line)?;
    let mark = &c[2];
    let next = if mark.len() > 1 {
        let n = mark[..mark.len() - 1].parse::<usize>().ok()?;
        format!("{}{}", n + 1, &mark[mark.len() - 1..])
    } else {
        mark.to_owned()
    };
    let task = if c.get(4).is_some() { "[ ] " } else { "" };
    Some((c[0].len(), format!("{}{}{}{task}", &c[1], next, &c[3])))
}
fn shift_branch(doc: &str, at: usize, back: bool) -> Option<(String, usize)> {
    let start = doc[..at].rfind('\n').map_or(0, |i| i + 1);
    let depth = ITEM.captures(&doc[start..])?[1].len();
    let prev = doc[..start]
        .lines()
        .rev()
        .take_while(|s| is_list_item(s) || s.starts_with([' ', '\t']))
        .filter_map(|s| ITEM.captures(s))
        .find(|c| {
            if back {
                c[1].len() < depth
            } else {
                c[1].len() <= depth
            }
        })?;
    let target = if back {
        prev[1].len()
    } else {
        if prev[1].len() != depth {
            return None;
        }
        depth + prev[2].len() + prev[3].len()
    };
    let mut after = doc[..start].to_string();
    let mut end = start;
    for line in doc[start..].split_inclusive('\n') {
        if end != start && line.len() - line.trim_start_matches([' ', '\t']).len() <= depth {
            break;
        }
        after.push_str(&" ".repeat(target));
        after.push_str(&line[depth..]);
        end += line.len();
    }
    after.push_str(&doc[end..]);
    Some(renumber(
        after,
        start + target + at.saturating_sub(start + depth),
        true,
    ))
}

// Only rewrite numbering from the changed item to the end of this list.
fn renumber(doc: String, mut at: usize, moved: bool) -> (String, usize) {
    let start = doc[..at].rfind('\n').map_or(0, |i| i + 1);
    let mut first = start;
    for line in doc[..start].split_inclusive('\n').rev() {
        if !ITEM.is_match(line) && !line.starts_with([' ', '\t']) {
            break;
        }
        first -= line.len();
    }
    let mut levels = std::collections::BTreeMap::new();
    let mut result = doc[..first].to_owned();
    let mut offset = first;
    for line in doc[first..].split_inclusive('\n') {
        let Some(c) = ITEM.captures(line) else {
            if !line.starts_with([' ', '\t']) {
                break;
            }
            result.push_str(line);
            offset += line.len();
            continue;
        };
        let depth = c[1].len();
        levels.retain(|&k, _| k <= depth);
        let mark = c.get(2).unwrap().as_str();
        if mark.len() == 1 {
            levels.remove(&depth);
            result.push_str(line);
        } else {
            let (digits, sep) = mark.split_at(mark.len() - 1);
            let old = digits.parse::<usize>().unwrap();
            let number = if offset < start {
                old
            } else {
                levels
                    .get(&depth)
                    .filter(|(_, s)| *s == sep)
                    .map_or(if moved && offset == start { 1 } else { old }, |(n, _)| {
                        n + 1
                    })
            };
            levels.insert(depth, (number, sep));
            let value = if number == old {
                digits.to_owned()
            } else {
                number.to_string()
            };
            if offset == start && at >= offset + depth + digits.len() {
                at = at - digits.len() + value.len();
            }
            result.push_str(&c[1]);
            result.push_str(&value);
            result.push_str(&line[depth + digits.len()..]);
        }
        offset += line.len();
    }
    result.push_str(&doc[offset..]);
    (result, at)
}
impl Editor {
    pub(crate) fn list_key(
        &mut self,
        indent: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(l) = &self.live else { return false };
        if l.cell || l.marked.is_some() || self.span.is_some() || !l.selection().is_empty() {
            return false;
        }
        let at = self.range().start + l.cursor();
        let doc = self.snapshot(cx);
        let start = doc[..at].rfind('\n').map_or(0, |p| p + 1);
        let line = doc[start..].split(['\r', '\n']).next().unwrap();
        let Some((prefix, next)) = continuation(line) else {
            return false;
        };
        let change = if let Some(back) = indent {
            shift_branch(&doc, at, back)
        } else if line[prefix..].trim().is_empty() {
            if !line.starts_with([' ', '\t']) {
                self.splice_doc(start..start + line.len(), "", w, cx);
                return true;
            }
            shift_branch(&doc, at, true)
        } else if at >= start + prefix {
            let mut after = doc.clone();
            let insert = format!("{}{next}", self.newline);
            after.insert_str(at, &insert);
            Some(renumber(after, at + insert.len(), false))
        } else {
            return false;
        };
        if let Some((after, pos)) = change {
            self.history.observe(&doc, &after);
            self.restore_doc(after, pos, w, cx);
        }
        true
    }
}
#[derive(Clone)]
pub(crate) struct DragBlock(
    pub usize,
    pub tabs::split::Buffer,
    pub String,
    pub std::rc::Rc<std::cell::Cell<Option<(usize, bool)>>>,
);
impl DragBlock {
    pub fn after(&self, i: usize) -> bool {
        self.3
            .get()
            .filter(|(n, _)| *n == i)
            .map_or(self.0 < i, |(_, after)| after)
    }
}
impl Render for DragBlock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(ink::active())
            .text_color(ink::accent())
            .max_w(px(330.))
            .child(div().truncate().text_sm().child(self.2.clone()))
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(crate::locale::tr("移动选中块 · ⌥ / Alt 拖动复制")),
            )
    }
}
#[cfg(test)]
fn moved(doc: &str, from: usize, to: usize, nl: &str) -> Option<(String, usize)> {
    reorder(doc, from, from + 1, to, nl)
}

// Rotate two contiguous source slices, leaving everything outside the move untouched.
fn reorder(doc: &str, from: usize, end: usize, to: usize, nl: &str) -> Option<(String, usize)> {
    let parsed = blocks(doc);
    if (from..end).contains(&to) || end <= from {
        return None;
    }
    let (first, middle, last) = if to < from {
        (to, from, end - 1)
    } else {
        (from, end, to)
    };
    let start = |i: usize| -> Option<usize> {
        let pos = parsed.get(i)?.source.start;
        let line = doc[..pos].rfind('\n').map_or(0, |n| n + 1);
        doc[line..pos].trim().is_empty().then_some(line)
    };
    let a = start(first)?;
    let b = parsed.get(middle - 1)?.source.end;
    let c = start(middle)?;
    let d = parsed.get(last)?.source.end;
    let gap = doc.get(b..c)?;
    if !gap.trim().is_empty() || !gap.contains('\n') {
        return None;
    }
    let mut out = String::with_capacity(doc.len() + nl.len() * 3);
    out.push_str(&doc[..a]);
    if a > 0 && !doc[..a].ends_with(&nl.repeat(2)) {
        out.push_str(nl);
    }
    let before = out.len();
    out.push_str(doc.get(c..d)?);
    out.push_str(gap);
    if gap.matches('\n').count() == 1 {
        out.push_str(nl);
    }
    let after = out.len();
    out.push_str(doc.get(a..b)?);
    if !doc[d..].trim().is_empty() && !doc[d..].starts_with(&nl.repeat(2)) {
        out.push_str(nl);
    }
    out.push_str(&doc[d..]);
    Some((out, if to < from { before } else { after }))
}
pub(crate) fn drag_range(
    parsed: &[Block],
    from: usize,
    selection: Option<Range<usize>>,
    folds: &super::writing::Folds,
) -> Option<Range<usize>> {
    let mut r = from..from.checked_add(1)?;
    parsed.get(from)?;
    if let Some(sel) = selection.filter(|s| !s.is_empty()) {
        let a = parsed.partition_point(|b| b.source.end <= sel.start);
        let b = parsed.partition_point(|b| b.source.start < sel.end);
        if (a..b).contains(&from) {
            r = a..b;
        }
    }
    for (&i, _) in folds.range(r.clone()) {
        r.end = r.end.max(super::writing::section_end(parsed, i));
    }
    Some(r)
}
fn duplicate(
    doc: &str,
    parsed: &[Block],
    r: Range<usize>,
    to: usize,
    nl: &str,
) -> Option<(String, usize)> {
    let line = |i: usize| {
        let a = parsed.get(i)?.source.start;
        let p = doc[..a].rfind('\n').map_or(0, |i| i + 1);
        doc[p..a].trim().is_empty().then_some(p)
    };
    let body = doc.get(line(r.start)?..parsed.get(r.end - 1)?.source.end)?;
    if body.trim().is_empty() {
        return None;
    }
    let mut out = doc.to_owned();
    let sep = nl.repeat(2);
    let pos = if to < r.start {
        let pos = line(to)?;
        out.insert_str(pos, &format!("{body}{sep}"));
        pos
    } else {
        let at = parsed.get(to)?.source.end;
        if !doc[at..].split('\n').next()?.trim().is_empty() {
            return None;
        }
        out.insert_str(at, &format!("{sep}{body}"));
        at + sep.len()
    };
    Some((out, pos))
}
impl Editor {
    pub(crate) fn select_blocks_to(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        let anchor = self.active.unwrap_or(i);
        let parsed = blocks(&self.snapshot(cx));
        if parsed.len() != self.blocks.len() || i >= parsed.len() || anchor >= parsed.len() {
            return;
        }
        self.span = Some((
            parsed[anchor.min(i)].source.start,
            parsed[anchor.max(i)].source.end,
        ));
        w.focus(&self.focus);
        cx.notify();
    }
    pub(crate) fn move_block(
        &mut self,
        from: usize,
        to: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.snapshot(cx);
        if from >= self.blocks.len()
            || to >= self.blocks.len()
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return;
        }
        let parsed = blocks(&doc);
        if [from, to].iter().any(|&i| {
            parsed
                .get(i)
                .is_none_or(|b| b.source.start != self.block_start(i))
        }) {
            return;
        }
        if self.raw || self.pending || parsed.len() != self.blocks.len() {
            return;
        }
        let extent = |i| {
            if self.tools.writing.folds.contains_key(&i) {
                super::writing::section_end(&parsed, i)
            } else {
                i + 1
            }
        };
        let Some(range) = drag_range(
            &parsed,
            from,
            self.selection_range(),
            &self.tools.writing.folds,
        ) else {
            return;
        };
        let from = range.start;
        let end = range.end;
        if range.contains(&to) {
            return;
        }
        let target = if from < to { extent(to) - 1 } else { to };
        if w.modifiers().alt {
            if let Some((after, pos)) = duplicate(&doc, &parsed, range, target, self.newline) {
                if !crate::history::fits_drag(&doc, &after) {
                    self.message = "复制超出撤销容量，未更改正文".into();
                    cx.notify();
                    return;
                }
                self.history.observe(&doc, &after);
                self.restore_doc(after, pos, w, cx);
            } else {
                self.message = "无法安全复制该选区".into();
                cx.notify();
            }
            return;
        }
        if let Some((after, pos)) = reorder(&doc, from, end, target, self.newline) {
            if !crate::history::fits_drag(&doc, &after) {
                self.message = "移动超出撤销容量，未更改正文".into();
                cx.notify();
                return;
            }
            if doc == after {
                return;
            }

            let movement = crate::history::Move {
                range: if target < from {
                    (target, from, end)
                } else {
                    (from, end, target + 1)
                },
                caret: [parsed[from].source.start, pos],
            };
            self.history.observe(&self.doc, &doc);
            self.history.record(&doc, &after, Some(movement));
            movement.apply(&mut self.tools.writing.folds, true);
            self.restore_doc(after, pos, w, cx);
        } else if from != to {
            self.message = "无法安全移动此块，请检查引用或分隔行".into();
            cx.notify();
        }
    }
}
