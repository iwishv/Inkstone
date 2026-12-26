use std::collections::VecDeque;

use super::writing::Folds;
const MAX_BYTES: usize = 16 * 1024 * 1024;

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
    baseline: Option<String>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
}

// Skip equal spans in bulk, then inspect only the first differing chunk.
// Byte indices are rounded to UTF-8 boundaries by the caller.
fn shared_bytes(a: &[u8], b: &[u8], reverse: bool) -> usize {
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

impl History {
    pub fn observe(&mut self, original: &str, current: &str) {
        self.record(original, current, None)
    }
    pub(crate) fn record(&mut self, original: &str, current: &str, movement: Option<Move>) {
        let old = self.baseline.as_deref().unwrap_or(original);
        if old == current {
            return;
        }
        let prefix = shared_bytes(old.as_bytes(), current.as_bytes(), false);
        let at = old.floor_char_boundary(prefix);
        let suffix = shared_bytes(&old.as_bytes()[at..], &current.as_bytes()[at..], true);
        let tail = old.len() - old.ceil_char_boundary(old.len() - suffix);
        self.undo.push_back(Change {
            movement,
            at,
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
        self.baseline = Some(current.to_owned());
    }

    #[cfg(test)]
    pub fn step(&mut self, forward: bool, current: &str) -> Option<(String, usize)> {
        self.step_with_folds(forward, current, &mut Folds::new())
    }
    pub(crate) fn step_with_folds(
        &mut self,
        forward: bool,
        current: &str,
        folds: &mut Folds,
    ) -> Option<(String, usize)> {
        if self.baseline.as_deref() != Some(current) {
            return None;
        }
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
        let mut result = current.to_owned();
        result.replace_range(change.at..change.at + remove.len(), insert);
        let pos = if let Some(m) = change.movement {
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
        self.baseline = Some(result.clone());
        Some((result, pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
