use std::collections::VecDeque;

struct Change {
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

impl History {
    pub fn observe(&mut self, original: &str, current: &str) {
        let old = self.baseline.as_deref().unwrap_or(original);
        if old == current {
            return;
        }
        let prefix = old
            .bytes()
            .zip(current.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let at = old.floor_char_boundary(prefix);
        let suffix = old[at..]
            .bytes()
            .rev()
            .zip(current[at..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let tail = old.len() - old.ceil_char_boundary(old.len() - suffix);
        self.undo.push_back(Change {
            at,
            before: old[at..old.len() - tail].into(),
            after: current[at..current.len() - tail].into(),
        });
        if self.undo.len() > 256 {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.baseline = Some(current.to_owned());
    }

    pub fn step(&mut self, forward: bool, current: &str) -> Option<(String, usize)> {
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
        let pos = change.at + insert.len();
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
