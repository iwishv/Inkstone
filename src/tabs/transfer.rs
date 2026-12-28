use super::*;
use crate::editor::smart::DragBlock;

fn transfer(
    source: &str,
    range: Range<usize>,
    target: &str,
) -> Option<(Range<usize>, String, usize)> {
    let mut cut = range.clone();
    let start = source[..cut.start].rfind('\n').map_or(0, |i| i + 1);
    if !source[start..cut.start].trim().is_empty() {
        return None;
    }
    cut.start = start;
    let block = source.get(cut.clone())?;
    if block.trim().is_empty() {
        return None;
    }
    let tail = &source[cut.end..];
    let gap = tail.len() - tail.trim_start_matches(['\r', '\n']).len();
    if gap > 0 {
        cut.end += gap;
    } else if tail.is_empty() {
        cut.start = source[..start].trim_end_matches(['\r', '\n']).len();
    } else if !tail.starts_with([' ', '\t']) {
        return None;
    }
    let nl = if target.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut next = target.to_owned();
    if !next.is_empty() {
        if !next.ends_with('\n') {
            next.push_str(nl);
        }
        if !next.ends_with(&nl.repeat(2)) {
            next.push_str(nl);
        }
    }
    let pos = next.len();
    next.push_str(&block.replace("\r\n", "\n").replace('\n', nl));
    Some((cut, next, pos))
}

impl Editor {
    pub(super) fn drop_block_on_tab(
        &mut self,
        drag: &DragBlock,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending
            || self.raw
            || self.embedded
            || !self.buffer_id.same(&drag.1)
            || i == self.tabs.index
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return;
        }
        let doc = self.snapshot(cx);
        let parsed = blocks(&doc);
        let from = drag.0;
        if parsed.len() != self.blocks.len()
            || parsed
                .get(from)
                .is_none_or(|b| b.source.start != self.block_start(from))
        {
            return;
        }
        let Some(group) = crate::editor::smart::drag_range(
            &parsed,
            from,
            self.selection_range(),
            &self.tools.writing.folds,
        ) else {
            return;
        };
        let (from, end) = (group.start, group.end);
        let range = parsed[from].source.start..parsed[end - 1].source.end;
        let Some(t) = self
            .tabs
            .parked
            .get_mut(i - usize::from(i > self.tabs.index))
        else {
            return;
        };
        let Some((cut, next, pos)) = transfer(&doc, range, &t.text) else {
            self.message = "无法安全移动此块，请检查段落边界".into();
            cx.notify();
            return;
        };
        if !crate::history::fits_drag(&t.text, &next)
            || (!w.modifiers().alt && cut.len() > crate::history::MAX_BYTES)
        {
            self.message = "拖动超出撤销容量，两个标签均未更改".into();
            cx.notify();
            return;
        }
        // Parked tabs have no autosave timer. Save a recovery copy before
        // touching the source. Each buffer keeps an independent undo entry.
        if let Err(e) = t.autosave.backup(t.path.as_deref(), &next) {
            self.message = format!("目标备份失败，未移动：{e}");
            cx.notify();
            return;
        }
        t.history.observe(&t.text, &next);
        t.text = next;
        t.cursor = Some(pos);
        t.dirty = true;
        let name = t
            .path
            .as_ref()
            .map(|p| label(p))
            .unwrap_or_else(|| format!("未命名 {}", i + 1));
        if w.modifiers().alt {
            self.message = format!("已复制至 {name} 末尾");
            cx.notify();
            return;
        }
        self.splice_doc(cut, "", w, cx);
        self.message = format!("已移至 {name} 末尾 · 两个标签可分别撤销");
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{blocks, transfer};
    #[test]
    fn move_keeps_unrelated_content() {
        let mut s = "甲\n\n## 小节\n\n乙\n\n丙".to_owned();
        let b = blocks(&s);
        let (cut, next, pos) =
            transfer(&s, b[1].source.start..b[2].source.end, "原文\r\n").unwrap();
        s.replace_range(cut, "");
        assert_eq!(s, "甲\n\n丙");
        assert_eq!(&next[pos..], "## 小节\r\n\r\n乙");
        assert_eq!(&next[..pos], "原文\r\n\r\n");
        assert!(transfer("> hello", 2..7, "").is_none());
    }
}
