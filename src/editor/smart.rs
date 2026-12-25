use super::*;
#[cfg(test)]
mod tests {
    use super::{continuation, moved};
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
pub(crate) struct DragBlock(pub usize);
impl Render for DragBlock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(ink::active())
            .text_color(ink::accent())
            .child("移动段落")
    }
}
fn moved(doc: &str, from: usize, to: usize, nl: &str) -> Option<(String, usize)> {
    let blocks = blocks(doc);
    if from == to || blocks.get(from)?.inline.is_none() || blocks.get(to)?.inline.is_none() {
        return None;
    }
    let mut order: Vec<_> = (0..blocks.len()).collect();
    order.remove(from);
    order.insert(to, from);
    let mut out = String::new();
    let mut end = 0;
    let mut pos = 0;
    for (i, &index) in order.iter().enumerate() {
        let gap = doc.get(end..blocks[i].source.start)?;
        out.push_str(gap);
        if i > 0 && order[i - 1] + 1 != index && gap.matches('\n').count() == 1 {
            out.push_str(nl);
        }
        if index == from {
            pos = out.len();
        }
        out.push_str(doc.get(blocks[index].source.clone())?);
        end = blocks[i].source.end;
    }
    out.push_str(&doc[end..]);
    Some((out, pos))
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
        if let Some((after, pos)) = moved(&doc, from, to, self.newline) {
            self.history.observe(&doc, &after);
            self.restore_doc(after, pos, w, cx);
        }
    }
}
