use super::*;

pub(super) fn score(name: &str, q: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let name = name.to_lowercase();
    let stem = name.rsplit('/').next().unwrap_or(&name);
    if stem == q || stem.strip_suffix(".md") == Some(q) {
        return Some(0);
    }
    if stem.starts_with(q) {
        return Some(1);
    }
    if stem.contains(q) {
        return Some(2);
    }
    if name.contains(q) {
        return Some(3);
    }
    let mut chars = name.chars();
    let mut gaps = 0;
    for c in q.chars() {
        gaps += chars.position(|a| a == c)?;
    }
    Some(4 + gaps)
}
pub(super) fn links(text: &str) -> Vec<(Range<usize>, String)> {
    use pulldown_cmark::{Event, Parser, Tag};
    static WIKI: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\[\[([^\[\]\n\r]+)\]\]").unwrap());
    if !text.contains("[[") {
        return vec![];
    }
    let mut ignored = Parser::new(text)
        .into_offset_iter()
        .filter_map(|(e, r)| {
            matches!(e, Event::Code(_) | Event::Start(Tag::CodeBlock(_))).then_some(r)
        })
        .peekable();
    let mut out = vec![];
    for m in WIKI.captures_iter(text) {
        let at = m.get(0).unwrap().range();
        while ignored.peek().is_some_and(|r| r.end <= at.start) {
            ignored.next();
        }
        if ignored.peek().is_some_and(|r| r.start < at.end) || text[..at.start].ends_with('\\') {
            continue;
        }
        let name = m[1].split(['|', '#']).next().unwrap().trim();
        if !name.is_empty() {
            out.push((at, name.to_owned()));
        }
    }
    out
}
fn stem(name: &str) -> &str {
    if workspace::note(Path::new(name)) {
        name.rsplit_once('.').unwrap().0
    } else {
        name
    }
}
fn key(name: &str) -> String {
    name.to_lowercase()
}
#[derive(Default)]
pub(super) struct Index {
    pub(super) paths: Vec<String>,
    names: HashMap<String, Vec<usize>>,
    pub(super) partial: bool,
}
impl Index {
    pub(super) fn build(root: &Path) -> Self {
        let mut index = Self::default();
        let mut dirs = vec![root.to_owned()];
        let mut left = 20000;
        'scan: while let Some(dir) = dirs.pop() {
            if dir.canonicalize().ok().as_ref() != Some(&dir) {
                index.partial = true;
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                index.partial = true;
                continue;
            };
            for e in entries.flatten() {
                if left == 0 {
                    index.partial = true;
                    break 'scan;
                }
                left -= 1;
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(kind) = e.file_type() else { continue };
                let p = e.path();
                if kind.is_dir() {
                    dirs.push(p);
                } else if kind.is_file()
                    && workspace::note(&p)
                    && let Some(name) = p.strip_prefix(root).ok().and_then(Path::to_str)
                {
                    index.paths.push(platform::relative_name(name));
                }
            }
        }
        index.paths.sort();
        for (i, name) in index.paths.iter().enumerate() {
            index
                .names
                .entry(format!("./{}", key(name)))
                .or_default()
                .push(i);
            let file = name.rsplit('/').next().unwrap();
            for alias in [name.as_str(), stem(name), file, stem(file)] {
                let ids = index.names.entry(key(alias)).or_default();
                if ids.last() != Some(&i) {
                    ids.push(i);
                }
            }
        }
        index
    }
    pub(super) fn candidates(&self, name: &str) -> &[usize] {
        self.names
            .get(&key(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub(super) fn title(&self, i: usize) -> String {
        let path = &self.paths[i];
        let file = path.rsplit('/').next().unwrap();
        for name in [stem(file), stem(path), path] {
            if self.candidates(name) == [i] {
                return name.to_owned();
            }
        }
        format!("./{path}")
    }
}

pub(super) fn catalog(
    root: PathBuf,
    mode: Mode,
    active: Option<(PathBuf, String)>,
    recent: Vec<PathBuf>,
    jump: Option<String>,
) -> (Vec<Choice>, String) {
    let index = Index::build(&root);
    let mut rows = Vec::new();
    let mut partial = index.partial;
    if mode == Mode::Relations {
        let Some((path, text)) = active else {
            return (rows, "请先打开目录内的笔记".into());
        };
        let Some(id) = index.paths.iter().position(|n| root.join(n) == path) else {
            return (rows, "当前笔记不在此目录中".into());
        };
        let mut bytes = 32 * 1024 * 1024usize;
        for (i, name) in index.paths.iter().enumerate() {
            let p = root.join(name);
            if i == id {
                continue;
            }
            if bytes == 0 {
                partial = true;
                break;
            }
            let Ok(doc) = agent::work::resolve(&root, name).and_then(|p| agent::work::read(&p))
            else {
                partial = true;
                continue;
            };
            bytes = bytes.saturating_sub(doc.len());
            if links(&doc).iter().any(|(_, n)| index.candidates(n) == [id]) {
                rows.push(Choice {
                    caption: name.clone(),
                    detail: "↙ 反向引用".into(),
                    path: Some(p),
                    insert: None,
                });
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (_, name) in links(&text) {
            if !seen.insert(name.clone()) {
                continue;
            }
            let (detail, path) = match index.candidates(&name) {
                [n] => ("↗ 当前笔记引用", Some(root.join(&index.paths[*n]))),
                [] => ("失效 · 未找到目标", None),
                _ => ("同名 · 请使用相对路径", None),
            };
            rows.push(Choice {
                caption: format!("[[{name}]]"),
                detail: detail.into(),
                path,
                insert: None,
            });
        }
    } else {
        for (i, name) in index.paths.iter().enumerate() {
            if jump
                .as_ref()
                .is_some_and(|n| !index.candidates(n).contains(&i))
            {
                continue;
            }
            let path = root.join(name);
            let title = index.title(i);
            if mode == Mode::Link && title.contains(['[', ']', '|', '#', '\n']) {
                continue;
            }
            let recent = recent.contains(&path);
            rows.push(Choice {
                caption: name.clone(),
                detail: if recent {
                    "最近".into()
                } else {
                    String::new()
                },
                path: Some(path),
                insert: Some(format!("[[{title}]]")),
            });
        }
        rows.sort_by_key(|item| {
            recent
                .iter()
                .position(|p| Some(p) == item.path.as_ref())
                .unwrap_or(usize::MAX)
        });
    }
    let status = if partial {
        "部分文件未索引"
    } else if jump.is_some() && rows.is_empty() {
        "链接目标不存在"
    } else if jump.is_some() && rows.len() > 1 {
        "存在同名笔记，请选择"
    } else {
        ""
    };
    (rows, status.into())
}
#[cfg(test)]
mod tests {
    use super::{Index, Mode, catalog, links, score};
    use std::fs;
    #[test]
    fn wiki_excludes_code() {
        let doc = "[[甲|链接]] `[[乙]]`\n\n```\n[[丙]]\n```\n";
        assert_eq!(
            links(doc).into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            ["甲"]
        );
        assert!(score("HexPlane.md", "hpl").is_some());
    }
    #[test]
    fn duplicate_and_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("子")).unwrap();
        for file in ["甲.md", "子/甲.md", ".隐藏.md", "乙.md"] {
            fs::write(root.join(file), "[[乙]]").unwrap();
        }
        let idx = Index::build(&root);
        assert_eq!(idx.paths.len(), 3);
        assert_eq!(idx.candidates("甲").len(), 2);
        assert_eq!(idx.title(idx.candidates("子/甲")[0]), "子/甲");
        let p = root.join("乙.md");
        let (items, _) = catalog(root.clone(), Mode::Open, None, vec![p.clone()], None);
        assert_eq!(items[0].caption, "乙.md");
        let (rows, _) = catalog(
            root,
            Mode::Relations,
            Some((p, "[[甲]] [[丙]]".into())),
            vec![],
            None,
        );
        assert_eq!(rows.len(), 4);
        assert_eq!(rows.iter().filter(|c| c.path.is_none()).count(), 2);
    }
}
