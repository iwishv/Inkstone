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
                book.keys
                    .entry(key.clone())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(book.entries.len()));
                book.entries.push(Caption {
                    key,
                    title: title.chars().take(56).collect(),
                    number: format!("{word} {n}"),
                    block: i,
                });
            }
            book.start.insert(i, start..book.entries.len());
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
