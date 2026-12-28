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
    for (r, _) in &mut b.ref_sources {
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

// Bound local reparsing to plain paragraphs between intact blank lines.
// Anything which might affect Markdown structure goes through the full parser.
fn patch_pair(old: &str, next: &str, parsed: &mut Vec<Block>, first: usize) -> Option<usize> {
    let i = parsed.partition_point(|b| b.source.end < first);
    let start = parsed.get(i)?.source.start;
    let blank = |s: &str| s.starts_with("\n\n") || s.starts_with("\r\n\r\n");
    if start > first
        || (start != 0 && !old[..start].ends_with("\n\n") && !old[..start].ends_with("\r\n\r\n"))
    {
        return None;
    }
    let plain = |s: &str| {
        !s.is_empty()
            && s.trim() == s
            && s.chars()
                .all(|c| c.is_alphanumeric() || c == ' ' || (!c.is_ascii() && !c.is_control()))
    };
    let delta = next.len() as isize - old.len() as isize;
    let suffix = old.as_bytes()[first..]
        .iter()
        .rev()
        .zip(next.as_bytes()[first..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    for count in 1..=32 {
        let b = parsed.get(i + count - 1)?;
        let end = b.source.end;
        if end - start > 65536 || b.inline.is_none() || !plain(&old[b.source.clone()]) {
            return None;
        }
        if count > 1
            && !matches!(
                &old[parsed[i + count - 2].source.end..b.source.start],
                "\n\n" | "\r\n\r\n"
            )
        {
            return None;
        }
        if end < old.len() - suffix {
            continue;
        }
        if end != old.len() && !blank(&old[end..]) {
            return None;
        }
        let src = next.get(start..end.checked_add_signed(delta)?)?;
        if src.len() > 65536 {
            return None;
        }
        let mut parts = src.split("\r\n\r\n").flat_map(|s| s.split("\n\n"));
        let n = parts.clone().take(33).count();
        if n > 32 || !parts.all(plain) {
            return None;
        }
        let mut fresh = blocks(src);
        if fresh.len() != n || fresh.iter().any(|b| b.inline.is_none()) {
            return None;
        }
        for b in &mut fresh {
            shift(b, start as isize);
        }
        if delta != 0 {
            for b in &mut parsed[i + count..] {
                shift(b, delta);
            }
        }
        parsed.splice(i..i + count, fresh);
        return Some(i);
    }
    None
}

impl Editor {
    pub(crate) fn update_document(&mut self, next: String) {
        if self.doc == next {
            return;
        }
        let started = std::time::Instant::now();
        let first = common_prefix(&self.doc, &next);
        if !patch(&self.doc, &next, &mut self.blocks, first) {
            if let Some(i) = patch_pair(&self.doc, &next, &mut self.blocks, first) {
                self.layout_cache.invalidate_from(i);
                self.timing.local += 1;
            } else {
                self.timing.full += 1;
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
        } else {
            self.timing.local += 1;
        }
        self.timing.parse = started.elapsed();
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
    fn performance_multiline_paste_reuses_surroundings() {
        for sep in ["\n\n", "\r\n\r\n"] {
            let doc = ["开头", "原段", "末尾"].join(sep);
            let pasted = doc.replace("原段", &["第一段", "第二段🌱", "第三段e\u{301}"].join(sep));
            for (before, after) in [(&doc, &pasted), (&pasted, &doc)] {
                let mut parsed = blocks(before);
                let tail = parsed.last().unwrap().inline.clone().unwrap();
                assert_eq!(
                    patch_pair(before, after, &mut parsed, common_prefix(before, after)),
                    Some(1)
                );
                assert_eq!(format!("{parsed:?}"), format!("{:?}", blocks(after)));
                assert!(std::rc::Rc::ptr_eq(
                    &tail,
                    parsed.last().unwrap().inline.as_ref().unwrap()
                ));
            }
        }
    }
    #[test]
    fn split_join_matches_full_parse() {
        let a = "# 标题\n\n段落正文\n\n末尾";
        let b = "# 标题\n\n段落\n\n正文\n\n末尾";
        for (old, next) in [(a, b), (b, a)] {
            let mut parsed = blocks(old);
            assert_eq!(
                patch_pair(old, next, &mut parsed, common_prefix(old, next)),
                Some(1)
            );
            assert_eq!(format!("{parsed:?}"), format!("{:?}", blocks(next)));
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
#[test]
fn randomized_edit_history_and_incremental_parse() {
    let pieces = [
        "文",
        "🍎",
        "e\u{301}",
        "**中文**",
        "\r\n",
        "\n\n",
        "## 标题",
        "- [ ] 项目",
        "$$x^2$$",
        "a",
        " ",
        "![图](a)",
        "~",
        "|a|b|\n|---|---|\n|1|2|",
    ];
    let mut hits = 0;
    for seed in 1..=24u64 {
        let mut state = seed;
        let mut pick = |n: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 32) as usize % n
        };
        let mut history = crate::history::History::default();
        let mut doc = "段落\n\n接下来".to_owned();
        let mut parsed = blocks(&doc);
        let mut past = vec![];
        let mut future = vec![];
        for step in 0..200 {
            let op = pick(10);
            let next = if op < 3 {
                let forward = op == 2;
                let (src, dst) = if forward {
                    (&mut future, &mut past)
                } else {
                    (&mut past, &mut future)
                };
                let result = history.step(forward, &doc);
                let Some(expected) = src.pop() else {
                    assert!(result.is_none());
                    continue;
                };
                let (new, pos) = result.unwrap();
                assert_eq!(new, expected);
                assert!(new.is_char_boundary(pos));
                dst.push(doc.clone());
                new
            } else {
                let mut text = doc.clone();
                let start = text.floor_char_boundary(pick(text.len() + 1));
                let end = if op < 6 {
                    text.ceil_char_boundary((start + 1 + pick(15)).min(text.len()))
                } else {
                    start
                };
                text.replace_range(
                    start..end,
                    if op < 5 {
                        ""
                    } else {
                        pieces[pick(pieces.len())]
                    },
                );
                if text == doc {
                    continue;
                }
                history.observe(&doc, &text);
                past.push(doc.clone());
                future.clear();
                text
            };
            let full = blocks(&next);
            if patch(&doc, &next, &mut parsed, common_prefix(&doc, &next))
                || patch_pair(&doc, &next, &mut parsed, common_prefix(&doc, &next)).is_some()
            {
                hits += 1;
                assert_eq!(
                    format!("{parsed:?}"),
                    format!("{full:?}"),
                    "seed {seed} step {step}: {doc:?} -> {next:?}"
                );
            } else {
                parsed = full;
            }
            doc = next;
        }
    }
    assert!(hits > 100);
}
