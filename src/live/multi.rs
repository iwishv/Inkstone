use super::*;

#[derive(Default)]
pub(crate) struct Multi {
    pub ranges: Vec<Range<usize>>,
    pub(crate) original: String,
}
fn replace(doc: &str, ranges: &[Range<usize>], value: &str) -> Option<(String, Vec<Range<usize>>)> {
    let mut result = String::new();
    let mut cursor = 0;
    let mut next = Vec::new();
    for r in ranges {
        result.push_str(doc.get(cursor..r.start)?);
        doc.get(r.clone())?;
        result.push_str(value);
        cursor = r.end;
        let p = result.len();
        if next.last() != Some(&(p..p)) {
            next.push(p..p);
        }
    }
    result.push_str(doc.get(cursor..)?);
    Some((result, next))
}
impl Editor {
    pub(super) fn multi_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let cmd = key.modifiers.secondary();
        if cmd && key.key == "d" && !key.modifiers.shift && !key.modifiers.alt {
            let Some(l) = self.live.as_ref().filter(|l| l.part.is_none()) else {
                return false;
            };
            let doc = self.snapshot(cx);
            let mut sel = l.selection();
            if sel.is_empty() {
                let Some((i, word)) = l.text().split_word_bound_indices().find(|(i, v)| {
                    *i <= l.cursor() && l.cursor() < *i + v.len() && !v.trim().is_empty()
                }) else {
                    return true;
                };
                sel = i..i + word.len();
                self.live.as_mut().unwrap().select(sel);
                self.multi = Default::default();
                cx.notify();
                return true;
            }
            let start = self.range().start;
            let first = start + sel.start..start + sel.end;
            if self.multi.original != doc || self.multi.ranges.first() != Some(&first) {
                self.multi = Multi {
                    original: doc.clone(),
                    ranges: vec![first.clone()],
                };
            }
            let end = self.multi.ranges.last().unwrap().end;
            let needle = &doc[first];
            let parsed = blocks(&doc);
            let limit = self.multi.ranges[0].start;
            let can_wrap = end > limit;
            let stop = if can_wrap { doc.len() } else { limit };
            let hit = doc[end..stop]
                .match_indices(needle)
                .map(|(n, _)| end + n)
                .chain(
                    doc[..if can_wrap { limit } else { 0 }]
                        .match_indices(needle)
                        .map(|(n, _)| n),
                )
                .find_map(|a| {
                    let i = parsed.partition_point(|b| b.source.end < a);
                    parsed
                        .get(i)
                        .filter(|b| {
                            b.inline.is_some()
                                && b.source.start <= a
                                && a + needle.len() <= b.source.end
                        })
                        .map(|_| (i, a))
                });
            if let Some((i, a)) = hit {
                self.multi.ranges.push(a..a + needle.len());
                self.message = format!("{} 个选区 · Esc 退出", self.multi.ranges.len());
                if i < self.blocks.len() && !self.layout_cache.range.contains(&i) {
                    self.tools.jump = Some(i);
                }
            } else {
                self.message = "没有更多匹配项".into();
            }
            cx.notify();
            return true;
        }
        if self.multi.ranges.is_empty() {
            return false;
        }
        match (cmd, key.key.as_str()) {
            (false, "backspace" | "delete") => {
                return self.multi_input("", Some(key.key == "backspace"), w, cx);
            }
            (false, "enter") => return self.multi_input(self.newline, None, w, cx),
            (true, "v") => {
                if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    return self.multi_input(&t, None, w, cx);
                }
            }
            (false, "escape") => {
                self.multi = Default::default();
                cx.notify();
                return true;
            }
            (false, "left" | "right" | "up" | "down" | "tab" | "home" | "end") | (true, _) => {}
            _ => return false,
        }
        self.multi = Default::default();
        false
    }
    pub(super) fn multi_input(
        &mut self,
        value: &str,
        delete: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.multi.ranges.len() < 2 {
            return false;
        }
        let Multi {
            mut ranges,
            original,
        } = std::mem::take(&mut self.multi);
        if self.live.as_ref().is_none_or(|l| l.marked.is_none()) && self.snapshot(cx) != original {
            return false;
        }
        ranges.sort_unstable_by_key(|r| r.start);
        if let Some(back) = delete {
            for r in &mut ranges {
                if r.start != r.end {
                    continue;
                }
                if back {
                    r.start = original[..r.start]
                        .grapheme_indices(true)
                        .next_back()
                        .map_or(0, |(i, _)| i);
                } else {
                    r.end += original[r.end..].graphemes(true).next().map_or(0, str::len);
                }
            }
        }
        let Some((next, ranges)) = replace(&original, &ranges, value) else {
            return false;
        };
        self.history.observe(&original, &next);
        self.restore_doc(next.clone(), ranges[0].start, w, cx);
        if self.live.is_some() && ranges.len() > 1 {
            self.message = format!("{} 个光标 · Esc 退出", ranges.len());
            self.multi = Multi {
                ranges,
                original: next,
            };
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::replace;
    #[test]
    fn unicode_replace_and_type() {
        let (s, r) = replace("文a文", &[0..3, 4..7], "🙂").unwrap();
        assert_eq!(replace(&s, &r, "好").unwrap().0, "🙂好a🙂好");
        assert!(replace("abc", &[0..2, 1..3], "x").is_none());
    }
}
