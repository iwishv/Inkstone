use super::*;
#[cfg(test)]
mod tests {
    use super::{continuation, moved, reorder};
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
        if let Some(back) = indent {
            let mut after = doc.clone();
            let pos = if back {
                let count = if line.starts_with('\t') {
                    1
                } else {
                    line.bytes().take(2).take_while(|b| *b == b' ').count()
                };
                if count == 0 {
                    return true;
                }
                after.replace_range(start..start + count, "");
                at.saturating_sub(count).max(start)
            } else {
                let Some(prev) = doc[..start]
                    .trim_end()
                    .lines()
                    .next_back()
                    .and_then(|s| ITEM.captures(s))
                else {
                    return true;
                };
                let depth = line.len() - line.trim_start().len();
                let target = prev[1].len() + prev[2].len() + prev[3].len();
                if target <= depth {
                    return true;
                }
                after.insert_str(start, &" ".repeat(target - depth));
                at + target - depth
            };
            self.history.observe(&doc, &after);
            self.restore_doc(after, pos, w, cx);
        } else if line[prefix..].trim().is_empty() {
            self.splice_doc(start..start + line.len(), "", w, cx);
        } else if at >= start + prefix {
            self.splice_doc(at..at, &format!("{}{next}", self.newline), w, cx);
        } else {
            return false;
        }
        true
    }
}
#[derive(Clone)]
pub(crate) struct DragBlock(pub usize, pub tabs::split::Buffer);
impl Render for DragBlock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(ink::active())
            .text_color(ink::accent())
            .child("移动内容块 · 拖到标签可移至文末")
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
impl Editor {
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
        let target = if from < to { extent(to) - 1 } else { to };
        if let Some((after, pos)) = reorder(&doc, from, extent(from), target, self.newline) {
            if doc == after {
                return;
            }
            let end = extent(from);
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
