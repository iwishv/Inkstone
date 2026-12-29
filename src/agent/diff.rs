pub(super) struct Piece {
    pub old: Option<String>,
    pub new: Option<String>,
    pub keep: bool,
}
impl Piece {
    pub fn changed(&self) -> bool {
        self.old != self.new
    }
}
pub(super) fn compose(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .filter_map(|p| {
            if p.keep {
                p.old.as_deref()
            } else {
                p.new.as_deref()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
// Anchor on unchanged lines; edits between anchors are paired in order.
// None is an absent line, unlike Some("") which preserves blank lines.
pub(super) fn align(old: &str, new: &str) -> Vec<Piece> {
    let a = old.replace("\r\n", "\n");
    let b = new.replace("\r\n", "\n");
    let left: Vec<_> = if a.is_empty() {
        vec![]
    } else {
        a.split('\n').collect()
    };
    let right: Vec<_> = b.split('\n').collect();
    let (n, m) = (left.len(), right.len());
    let mut anchors = vec![];
    if (n + 1).saturating_mul(m + 1) <= 500_000 {
        let mut lengths = vec![0usize; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                let k = i * (m + 1) + j;
                lengths[k] = if !left[i].trim().is_empty() && left[i] == right[j] {
                    1 + lengths[k + m + 2]
                } else {
                    lengths[k + 1].max(lengths[k + m + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            let k = i * (m + 1) + j;
            if !left[i].trim().is_empty() && left[i] == right[j] {
                anchors.push((i, j));
                i += 1;
                j += 1;
            } else if lengths[k + 1] > lengths[k + m + 1] {
                j += 1;
            } else {
                i += 1;
            }
        }
    } else {
        // Avoid quadratic memory for very long notes.
        let mut positions = std::collections::HashMap::<&str, Vec<usize>>::new();
        for (i, &p) in right.iter().enumerate() {
            if !p.trim().is_empty() {
                positions.entry(p).or_default().push(i);
            }
        }
        let mut from = 0;
        for (i, p) in left.iter().enumerate() {
            if let Some(list) = positions.get(p)
                && let Some(&j) = list.get(list.partition_point(|&x| x < from))
            {
                anchors.push((i, j));
                from = j + 1;
            }
        }
    }
    let mut pieces = vec![];
    let (mut x, mut y) = (0, 0);
    for (i, j) in anchors.into_iter().chain([(n, m)]) {
        // Keep shared trailing separators out of insert/delete pairs.
        let tail = left[x..i]
            .iter()
            .rev()
            .zip(right[y..j].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        for k in 0..(i - x - tail).max(j - y - tail) {
            pieces.push(Piece {
                old: left[x..i - tail].get(k).map(|s| s.to_string()),
                new: right[y..j - tail].get(k).map(|s| s.to_string()),
                keep: false,
            });
        }
        for line in &left[i - tail..i] {
            pieces.push(Piece {
                old: Some((*line).into()),
                new: Some((*line).into()),
                keep: false,
            });
        }
        if i < n {
            pieces.push(Piece {
                old: Some(left[i].into()),
                new: Some(right[j].into()),
                keep: false,
            });
        }
        x = i + 1;
        y = j + 1;
    }
    pieces
}
#[cfg(test)]
mod tests {
    use super::{align, compose};
    #[test]
    fn reject_insertion_before_blank() {
        let mut changes = align("甲\n\n乙", "甲\n新增\n\n乙");
        changes[1].keep = true;
        assert_eq!(compose(&changes), "甲\n\n乙");
    }
    #[test]
    fn keep_one_line_in_same_paragraph() {
        let mut changes = align("甲\r\n乙🌱\r\n丙", "一\n二\n丙");
        changes[0].keep = true;
        assert_eq!(compose(&changes), "甲\n二\n丙");
    }
    #[test]
    fn reject_first_new_paragraph() {
        let mut p = align("", "首段\n\n末段");
        p[0].keep = true;
        assert_eq!(compose(&p), "\n末段");
        p[1].keep = true;
        assert_eq!(compose(&p), "末段");
    }
    #[test]
    fn partial_insert_remove() {
        let old = "甲\n\n删除\n\n乙\n\n末";
        let new = "新增\n\n甲\n\n乙\n\n新末";
        let mut p = align(old, new);
        assert_eq!(compose(&p), new);
        p[0].keep = true;
        p[1].keep = true;
        assert_eq!(compose(&p), "甲\n\n乙\n\n新末");
        for item in &mut p {
            item.keep = true;
        }
        assert_eq!(compose(&p), old);
    }
}
