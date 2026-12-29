use crate::Block;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Index {
    pub entries: Vec<Caption>,
    keys: BTreeMap<String, Option<usize>>,
    start: BTreeMap<usize, std::ops::Range<usize>>,
}
pub(crate) struct Caption {
    pub key: String,
    pub title: String,
    pub number: String,
    pub block: usize,
}
impl Index {
    pub fn new(blocks: &[Block], doc: &str) -> Self {
        let mut book = Self::default();
        let mut counts = [0, 0];
        let mut automatic_tables = Vec::new();
        for (i, b) in blocks.iter().enumerate() {
            let table = !b.rows.is_empty();
            if !table && b.images.is_empty() {
                continue;
            }
            let start = book.entries.len();
            let (prefix, word) = if table {
                ("tab:", "表")
            } else {
                ("fig:", "图")
            };
            let explicit = i
                .checked_sub(1)
                .and_then(|p| doc.get(blocks[p].source.clone()))
                .and_then(|s| s.trim().strip_prefix("<!--")?.strip_suffix("-->"))
                .map(str::trim)
                .filter(|k| {
                    k.starts_with(prefix)
                        && k.len() > 4
                        && !k.contains(['{', '}'])
                        && !k.contains(char::is_whitespace)
                });
            let header = b.text.lines().next().unwrap_or("").trim();
            for j in 0..if table { 1 } else { b.images.len() } {
                let id = if table { header } else { &b.images[j] };
                let title = if table || !header.is_empty() && b.images.len() == 1 {
                    header
                } else {
                    id.rsplit('/').next().unwrap_or(id)
                };
                let key = match explicit {
                    Some(name) if j == 0 => name.to_owned(),
                    _ => format!(
                        "{prefix}{:.12}",
                        format!("{:x}", Sha256::digest(id.as_bytes()))
                    ),
                };
                let n = &mut counts[usize::from(table)];
                *n += 1;
                if table && explicit.is_none() {
                    automatic_tables.push(book.entries.len());
                } else {
                    book.keys
                        .entry(key.clone())
                        .and_modify(|v| *v = None)
                        .or_insert(Some(book.entries.len()));
                }
                book.entries.push(Caption {
                    key,
                    title: title.chars().take(56).collect(),
                    number: format!("{word} {n}"),
                    block: i,
                });
            }
            book.start.insert(i, start..book.entries.len());
        }
        // Reserve explicit labels first, even those later in the document.
        // Keep the legacy header key for the first unclaimed occurrence.
        let mut suffixes = BTreeMap::new();
        for i in automatic_tables {
            let key = &mut book.entries[i].key;
            if book.keys.contains_key(key) {
                let next = suffixes.entry(key.clone()).or_insert(2usize);
                loop {
                    let candidate = format!("{key}-{next}");
                    *next += 1;
                    if !book.keys.contains_key(&candidate) {
                        *key = candidate;
                        break;
                    }
                }
            }
            book.keys.insert(key.clone(), Some(i));
        }
        book
    }
    pub fn get(&self, key: &str) -> Option<&Caption> {
        self.keys.get(key)?.map(|i| &self.entries[i])
    }
    pub fn at(&self, block: usize) -> &[Caption] {
        self.start
            .get(&block)
            .map_or(&[], |r| &self.entries[r.clone()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_table_labels_take_priority_and_still_report_duplicates() {
        let table = "| A | B |\n|---|---|\n|1|2|";
        let base = Index::new(&crate::blocks(table), table).entries[0]
            .key
            .clone();
        let doc = format!("{table}\n\n<!-- {base} -->\n{table}\n\n<!-- {base}-2 -->\n{table}");
        let index = Index::new(&crate::blocks(&doc), &doc);
        assert_eq!(index.get(&base).unwrap().number, "表 2");
        assert_eq!(index.get(&format!("{base}-2")).unwrap().number, "表 3");
        assert_eq!(index.get(&index.entries[0].key).unwrap().number, "表 1");
        let repeated = format!("{doc}\n\n<!-- {base} -->\n{table}");
        let index = Index::new(&crate::blocks(&repeated), &repeated);
        assert!(index.get(&base).is_none());
        assert!(index.get(&index.entries[0].key).is_some());
    }

    #[test]
    fn same_header_tables_resolve_independently() {
        let doc = "> | 模型 | 时间 |\n> |---|---|\n> | A | 1 |\n\n> | 模型 | 时间 |\n> |---|---|\n> | B | 2 |";
        let index = Index::new(&crate::blocks(doc), doc);
        assert_eq!(index.entries.len(), 2);
        for (i, entry) in index.entries.iter().enumerate() {
            let target = index.get(&entry.key).expect("自动标签不应重复");
            assert_eq!(target.number, format!("表 {}", i + 1));
        }
    }
}
