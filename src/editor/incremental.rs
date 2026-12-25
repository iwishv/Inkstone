use super::{Block, Editor, Range, blocks};

// Only absolute source coordinates move. Display spans, table rows and inline
// projections are relative to the block's rendered text.
fn shift(b: &mut Block, delta: isize) {
    let offset = |r: &mut Range<usize>| {
        r.start = r.start.checked_add_signed(delta).unwrap();
        r.end = r.end.checked_add_signed(delta).unwrap();
    };
    offset(&mut b.source);
    for f in &mut b.fields {
        offset(&mut f.source);
        if let Some(at) = &mut f.task {
            *at = at.checked_add_signed(delta).unwrap();
        }
    }
    for r in &mut b.math_sources {
        offset(r);
    }
    for size in b.sizes.iter_mut().flatten() {
        offset(&mut size.marker);
    }
}

fn common_prefix(old: &str, next: &str) -> usize {
    old.bytes()
        .zip(next.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(old.len().min(next.len()))
}
// Fast path for an isolated paragraph. Structural changes and reference
// definitions can alter other blocks and must use the full Markdown parser.
fn patch(old: &str, next: &str, parsed: &mut [Block], first: usize) -> bool {
    let i = parsed.partition_point(|b| b.source.end < first);
    let Some(b) = parsed.get(i) else { return false };
    let r = b.source.clone();
    let delta = next.len() as isize - old.len() as isize;
    let Some(end) = r.end.checked_add_signed(delta) else {
        return false;
    };
    let Some(text) = next.get(r.start..end) else {
        return false;
    };
    let isolated = |s: &str| !s.contains(['\n', '\r', '[', '<', '>']) && !s.trim().is_empty();
    if b.inline.is_none()
        || first < r.start
        || first > end
        || !isolated(&old[r.clone()])
        || !isolated(text)
        || old[r.end..] != next[end..]
        || !(r.start == 0
            || old[..r.start].ends_with("\n\n")
            || old[..r.start].ends_with("\r\n\r\n"))
        || !(r.end == old.len()
            || old[r.end..].starts_with("\n\n")
            || old[r.end..].starts_with("\r\n\r\n")
            || matches!(&old[r.end..], "\n" | "\r\n"))
    {
        return false;
    }
    let mut fresh = blocks(text);
    if fresh.len() != 1 || fresh[0].inline.is_none() || fresh[0].source != (0..text.len()) {
        return false;
    }
    let mut replacement = fresh.pop().unwrap();
    shift(&mut replacement, r.start as isize);
    parsed[i] = replacement;
    if delta != 0 {
        for tail in &mut parsed[i + 1..] {
            shift(tail, delta);
        }
    }
    true
}

impl Editor {
    pub(crate) fn update_document(&mut self, next: String) {
        if self.doc == next {
            return;
        }
        let first = common_prefix(&self.doc, &next);
        if !patch(&self.doc, &next, &mut self.blocks, first) {
            let parsed = blocks(&next);
            // Only carry measurements across matching Markdown boundaries.
            let unchanged = self
                .blocks
                .iter()
                .zip(&parsed)
                .take_while(|(a, b)| {
                    a.source.end <= first && a.source == b.source && a.text == b.text
                })
                .count();
            self.layout_cache.invalidate_from(unchanged);
            self.blocks = parsed;
        }
        self.doc = next;
        self.formulas.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_only_source_coordinates() {
        let old = "# 标题\r\n\r\n文字\r\n\r\n- [x] 项目\r\n\r\n![图|20](a)\r\n\r\n$$x$$\r\n\r\n|a|b|\r\n|---|---|\r\n|1|2|\r\n\r\n末尾";
        for value in ["**段落**🍎", "短"] {
            let mut parsed = blocks(old);
            let tail = parsed.last().unwrap().inline.clone().unwrap();
            let next = old.replace("文字", value);
            assert!(patch(old, &next, &mut parsed, common_prefix(old, &next)));
            assert!(std::rc::Rc::ptr_eq(
                &tail,
                parsed.last().unwrap().inline.as_ref().unwrap()
            ));
            assert_eq!(format!("{parsed:?}"), format!("{:?}", blocks(&next)));
        }
    }
    #[test]
    fn structural_edits_reparse() {
        for input in ["~~~", "x\n\n新段", "[ref]: url", "- 新项目", ""] {
            assert!(!patch(
                "abc",
                input,
                &mut blocks("abc"),
                common_prefix("abc", input)
            ));
        }
    }
}
