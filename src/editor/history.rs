use ropey::Rope;
use std::collections::VecDeque;
use std::{ops::Range, rc::Rc};

use super::writing::Folds;
pub(crate) const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(crate) struct Move {
    pub range: (usize, usize, usize), // two adjacent runs [a,b), [b,c)
    pub caret: [usize; 2],
}
impl Move {
    pub fn apply(self, folds: &mut Folds, forward: bool) {
        let (a, b, c) = self.range;
        let pivot = if forward { b } else { a + (c - b) };
        *folds = std::mem::take(folds)
            .into_iter()
            .map(|(i, title)| {
                let j = if (a..pivot).contains(&i) {
                    i + (c - pivot)
                } else if (pivot..c).contains(&i) {
                    i - (pivot - a)
                } else {
                    i
                };
                (j, title)
            })
            .collect();
    }
}
struct Change {
    movement: Option<Move>,
    at: usize,
    before: String,
    after: String,
}
#[derive(Default)]
pub struct History {
    baseline: Option<Rope>,
    live: Option<(Rc<()>, Range<usize>, usize)>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
}

// Skip equal spans in bulk, then inspect only the first differing chunk.
// Byte indices are rounded to UTF-8 boundaries by the caller.
pub(super) fn shared_bytes(a: &[u8], b: &[u8], reverse: bool) -> usize {
    let mut n = 0;
    let len = a.len().min(b.len());
    while n < len {
        let end = (n + 256).min(len);
        let span = |size: usize| {
            if reverse {
                size - end..size - n
            } else {
                n..end
            }
        };
        let (x, y) = (&a[span(a.len())], &b[span(b.len())]);
        if x != y {
            let bytes = x.iter().zip(y);
            return n + if reverse {
                bytes.rev().take_while(|(a, b)| a == b).count()
            } else {
                bytes.take_while(|(a, b)| a == b).count()
            };
        }
        n = end;
    }
    n
}

fn changed_edges(old: &str, current: &str) -> (usize, usize) {
    let prefix = shared_bytes(old.as_bytes(), current.as_bytes(), false);
    let at = old.floor_char_boundary(prefix);
    let suffix = shared_bytes(&old.as_bytes()[at..], &current.as_bytes()[at..], true);
    (at, old.len() - old.ceil_char_boundary(old.len() - suffix))
}

pub(crate) fn fits_drag(old: &str, current: &str) -> bool {
    let (at, tail) = changed_edges(old, current);
    old.len() + current.len() - 2 * (at + tail) <= MAX_BYTES
}

#[test]
fn reject_irreversible_move() {
    let text = "a".repeat(MAX_BYTES / 2);
    assert!(!fits_drag(&format!("b{text}"), &format!("{text}b")));
    assert!(fits_drag(&text, &format!("{text}b")));
}

impl History {
    pub fn observe(&mut self, original: &str, current: &str) {
        self.record(original, current, None)
    }
    pub(crate) fn record(&mut self, original: &str, current: &str, movement: Option<Move>) {
        self.live = None;
        if self
            .baseline
            .as_ref()
            .map_or(original == current, |r| r == current)
        {
            return;
        }
        let previous = self.baseline.as_ref().map(ToString::to_string);
        self.delta(
            previous.as_deref().unwrap_or(original),
            current,
            0,
            movement,
        );
        self.baseline = Some(Rope::from_str(current));
    }

    // Only the active span changes during a live session. Its length in
    // the undo baseline can differ from its length in the parsed document.
    pub(crate) fn observe_live(
        &mut self,
        original: &str,
        range: Range<usize>,
        body: &str,
        session: &Rc<()>,
    ) {
        let start = range.start;
        let len = match &self.live {
            Some((id, span, len)) if Rc::ptr_eq(id, session) && *span == range => *len,
            _ => {
                if self.baseline.as_ref().is_some_and(|r| r != original) {
                    self.observe(
                        original,
                        &[&original[..start], body, &original[range.end..]].concat(),
                    );
                    self.live = Some((session.clone(), range, body.len()));
                    return;
                }
                if &original[range.clone()] == body {
                    return;
                }
                range.len()
            }
        };
        let rope = self
            .baseline
            .get_or_insert_with(|| Rope::from_str(original));
        let previous = rope.slice(start..start + len);
        if previous == body {
            return;
        }
        let old = previous.to_string();
        self.delta(&old, body, start, None);
        let rope = self.baseline.as_mut().unwrap();
        if let Some(change) = self.undo.back() {
            rope.remove(change.at..change.at + change.before.len());
            rope.insert(change.at, &change.after);
        } else {
            // A single edit larger than the undo budget was discarded.
            rope.remove(start..start + len);
            rope.insert(start, body);
        }
        self.live = Some((session.clone(), range, body.len()));
    }

    fn delta(&mut self, old: &str, current: &str, offset: usize, movement: Option<Move>) {
        if old == current {
            return;
        }
        let (at, tail) = changed_edges(old, current);
        self.undo.push_back(Change {
            movement,
            at: offset + at,
            before: old[at..old.len() - tail].into(),
            after: current[at..current.len() - tail].into(),
        });
        let mut bytes = 0;
        let keep = self
            .undo
            .iter()
            .rev()
            .take(256)
            .take_while(|d| {
                bytes += d.before.len() + d.after.len();
                bytes <= MAX_BYTES
            })
            .count();
        if keep < self.undo.len() {
            self.undo.drain(..self.undo.len() - keep);
        }
        self.redo.clear();
    }

    #[cfg(test)]
    pub fn step(&mut self, forward: bool, current: &str) -> Option<(String, usize)> {
        self.step_with_folds(forward, current, &mut Folds::new())
    }
    pub(crate) fn entries(&self, forward: bool) -> Vec<String> {
        let label = |d: &Change| {
            let text = if d.after.is_empty() {
                &d.before
            } else {
                &d.after
            };
            let kind = if d.movement.is_some() {
                "移动"
            } else if d.after.is_empty() {
                "删除"
            } else if d.before.is_empty() {
                "插入"
            } else {
                "修改"
            };
            format!(
                "{kind} · {}",
                text.chars()
                    .take(44)
                    .collect::<String>()
                    .replace(['\n', '\r'], " ")
            )
        };
        if forward {
            self.redo.iter().rev().map(label).collect()
        } else {
            self.undo.iter().rev().map(label).collect()
        }
    }
    #[cfg(test)]
    pub(crate) fn step_with_folds(
        &mut self,
        forward: bool,
        current: &str,
        folds: &mut Folds,
    ) -> Option<(String, usize)> {
        self.travel(forward, 1, current, folds)
    }
    pub(crate) fn travel(
        &mut self,
        forward: bool,
        steps: usize,
        current: &str,
        folds: &mut Folds,
    ) -> Option<(String, usize)> {
        let available = if forward {
            self.redo.len()
        } else {
            self.undo.len()
        };
        if steps == 0 || steps > available || self.baseline.as_ref()? != current {
            return None;
        }
        let mut result = current.to_owned();
        let mut pos = 0;
        for _ in 0..steps {
            let change = if forward {
                self.redo.pop()?
            } else {
                self.undo.pop_back()?
            };
            let (remove, insert) = if forward {
                (&change.before, &change.after)
            } else {
                (&change.after, &change.before)
            };

            result.replace_range(change.at..change.at + remove.len(), insert);
            pos = if let Some(m) = change.movement {
                m.apply(folds, forward);
                m.caret[usize::from(forward)]
            } else {
                change.at + insert.len()
            };
            if forward {
                self.undo.push_back(change);
            } else {
                self.redo.push(change);
            }
        }
        self.live = None;
        self.baseline = Some(Rope::from_str(&result));
        Some((result, pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn continuous_changes_keep_redo_and_reject_stale_text() {
        let mut h = History::default();
        let mut folds = Default::default();
        let steps = [
            "标题\n\n原文",
            "## 标题\n\n原文",
            "## 标题\n\n|a|\n|---|",
            "## 标题\n\n|a|\n|---|\n\n![](p.png)",
            "## 标题\n\n|新|\n|---|\n\n![](p.png)",
        ];
        for p in steps.windows(2) {
            h.observe(p[0], p[1]);
        }
        assert!(h.travel(false, 4, "手动改动", &mut folds).is_none());
        assert_eq!(
            h.travel(false, 4, steps[4], &mut folds).unwrap().0,
            steps[0]
        );
        assert_eq!(h.travel(true, 4, steps[0], &mut folds).unwrap().0, steps[4]);
        assert!(h.travel(false, 5, steps[4], &mut folds).is_none());
        assert_eq!(h.step(false, steps[4]).unwrap().0, steps[3]);
        h.observe(steps[3], "保留手改");
        assert!(h.step(true, "保留手改").is_none());
    }
    #[test]
    fn live_utf8_undo_and_switch() {
        let mut h = History::default();
        let id = Rc::new(());
        let doc = "首\r\n\r\n原文\n\n尾";
        let start = doc.find("原文").unwrap();
        let span = start..start + "原文".len();
        for body in ["😀", "改😀", "改😀", "新"] {
            h.observe_live(doc, span.clone(), body, &id);
        }
        let edited = doc.replace("原文", "新");
        h.observe(doc, &edited);
        h.observe_live(&edited, 0..3, "开头", &Rc::new(()));
        let mut current = edited.replace("首", "开头");
        for expected in ["新", "改😀", "😀", "原文"] {
            current = h.step(false, &current).unwrap().0;
            assert_eq!(current, doc.replace("原文", expected));
        }
        assert!(h.step(false, &current).is_none());
        assert_eq!(h.step(true, doc).unwrap().0, doc.replace("原文", "😀"));
    }
    #[test]
    fn undo_across_chunk_boundaries() {
        for pos in [0, 1, 255, 256, 257, 1024] {
            let prefix = "a".repeat(pos);
            let suffix = "中".repeat(513);
            let before = format!("{prefix}😀{suffix}");
            for change in ["", "😃", "新文本", "😀x"] {
                let after = format!("{prefix}{change}{suffix}");
                let mut h = History::default();
                h.observe(&before, &after);
                assert_eq!(h.step(false, &after).unwrap().0, before);
                assert_eq!(h.step(true, &before).unwrap().0, after);
            }
        }
    }
    #[test]
    fn multiple_paragraphs_and_unicode() {
        let mut h = History::default();
        let a = "中文\r\n\r\n😀";
        let b = "中枢\r\n\r\n😀";
        let c = "中枢\r\n\r\n😃";
        h.observe(a, b);
        h.observe(b, c);
        assert_eq!(h.step(false, c).unwrap().0, b);
        assert_eq!(h.step(false, b).unwrap().0, a);
        assert_eq!(h.step(true, a).unwrap().0, b);
        h.observe(b, "新文本");
        assert!(h.step(true, "新文本").is_none());
        assert!(h.step(false, "其他文件").is_none());
    }
}
#[test]
fn move_duplicate_titles_and_undo() {
    let mut folds = Folds::from([(0, "同名".into()), (2, "同名".into())]);
    let mut history = History::default();
    let m = Move {
        range: (0, 2, 5),
        caret: [0, 3],
    };
    history.record("abcde", "cdeab", Some(m));
    m.apply(&mut folds, true);
    assert_eq!(folds.keys().copied().collect::<Vec<_>>(), [0, 3]);
    assert_eq!(
        history.step_with_folds(false, "cdeab", &mut folds),
        Some(("abcde".into(), 0))
    );
    assert_eq!(folds.keys().copied().collect::<Vec<_>>(), [0, 2]);
    assert_eq!(
        history.step_with_folds(true, "abcde", &mut folds),
        Some(("cdeab".into(), 3))
    );
    assert_eq!(folds.keys().copied().collect::<Vec<_>>(), [0, 3]);
}
#[test]
fn undo_budget_keeps_newest_changes() {
    let mut h = History::default();
    let big = "x".repeat(MAX_BYTES / 2 + 1);
    h.observe("", &big);
    h.observe(&big, "");
    assert_eq!(h.undo.len(), 1);
    let (text, _) = h.step(false, "").unwrap();
    assert_eq!(text.len(), big.len());
    assert!(h.step(false, &text).is_none());
    assert_eq!(h.step(true, &text).unwrap().0, "");
}
