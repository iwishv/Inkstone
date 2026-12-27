use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub(super) struct Catalog {
    notes: BTreeMap<String, Vec<String>>,
    pub active: Option<String>,
    partial: bool,
}
fn parse(text: &str) -> BTreeSet<String> {
    use pulldown_cmark::{Event, Parser, Tag};
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:^|[\s，。、（(])(#[\pL\pN_][\pL\pN_/-]{0,63})\b").unwrap()
    });
    let mut ignored = Parser::new(text)
        .into_offset_iter()
        .filter_map(|(e, r)| {
            matches!(
                e,
                Event::Code(_)
                    | Event::Start(Tag::CodeBlock(_))
                    | Event::Html(_)
                    | Event::InlineHtml(_)
            )
            .then_some(r)
        })
        .peekable();
    let mut tags = BTreeSet::new();
    for m in TAG.captures_iter(text) {
        let t = m.get(1).unwrap();
        while ignored.peek().is_some_and(|r| r.end <= t.start()) {
            ignored.next();
        }
        if !ignored.peek().is_some_and(|r| r.start < t.end()) {
            tags.insert(t.as_str().to_lowercase());
        }
    }
    tags
}
pub(super) fn collect(root: &Path, active: Option<(PathBuf, String)>) -> Catalog {
    let idx = Index::build(root);
    let mut result = Catalog {
        partial: idx.partial,
        ..Default::default()
    };
    let mut left = 16 * 1024 * 1024usize;
    for name in idx.paths {
        if left == 0 {
            result.partial = true;
            break;
        }
        let text = if let Some((_, text)) = active.as_ref().filter(|(p, _)| *p == root.join(&name))
        {
            text.clone()
        } else {
            let Ok(t) = agent::work::resolve(root, &name).and_then(|p| agent::work::read(&p))
            else {
                result.partial = true;
                continue;
            };
            t
        };
        left = left.saturating_sub(text.len());
        for tag in parse(&text) {
            left = left.saturating_sub(name.len() + tag.len() + 64);
            if left == 0 {
                result.partial = true;
                break;
            }
            result.notes.entry(tag).or_default().push(name.clone());
        }
    }
    result
}
impl Navigator {
    pub(super) fn list_tags(&mut self, tag: Option<String>, cx: &App) {
        let Some(root) = &self.root else {
            return;
        };
        self.items = if let Some(names) = tag.as_ref().and_then(|t| self.tags.notes.get(t)) {
            names
                .iter()
                .map(|name| Choice {
                    caption: name.clone(),
                    path: Some(root.join(name)),
                    detail: String::new(),
                    insert: None,
                })
                .collect()
        } else {
            self.tags
                .notes
                .iter()
                .map(|(tag, notes)| Choice {
                    caption: tag.clone(),
                    detail: format!("{} 篇", notes.len()),
                    path: None,
                    insert: None,
                })
                .collect()
        };
        self.tags.active = tag;
        self.status = format!(
            "共 {} 项 · 最多显示 100 项，可输入筛选{}",
            self.items.len(),
            if self.tags.partial {
                " · 部分文件未索引"
            } else {
                ""
            }
        );
        self.filter(cx);
    }
}
impl Editor {
    pub(super) fn tag_controls(&self, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().items_center().gap_2().py_1();
        if let Some(t) = &self.nav.tags.active {
            row = row
                .child(button("全部标签").on_click(cx.listener(|s, _, w, cx| {
                    s.nav.input.update(cx, |v, cx| v.set_value("", w, cx));
                    s.nav.list_tags(None, cx);
                    cx.notify();
                })))
                .child(t.clone());
        }
        row.child(
            button("添加至当前笔记").on_click(cx.listener(|s, _, w, cx| {
                if s.pending || s.path != s.nav.origin || s.nav.root.is_none() {
                    return;
                }
                let tag = s.nav.tags.active.clone().unwrap_or_else(|| {
                    format!(
                        "#{}",
                        s.nav
                            .input
                            .read(cx)
                            .value()
                            .trim()
                            .trim_start_matches('#')
                            .to_lowercase()
                    )
                });
                let text = s.snapshot(cx);
                if !parse(&tag).contains(&tag) {
                    s.nav.status = "请输入单个标签，例如 #论文/实验".into();
                } else if parse(&text).contains(&tag) {
                    s.nav.status = "当前笔记已有该标签".into();
                } else {
                    let suffix = if text.is_empty() {
                        tag
                    } else {
                        format!("{}{0}{tag}", s.newline)
                    };
                    let at = text.len();
                    s.close_nav(w, cx);
                    s.splice_doc(at..at, &suffix, w, cx);
                }
                cx.notify();
            })),
        )
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn tag_catalog() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    fs::write(
        root.join("a.md"),
        "#研究 #研究 \n`#代码`\n\n```\n#隐藏\n```",
    )
    .unwrap();
    fs::write(root.join("b.md"), "#旧版").unwrap();
    let catalog = collect(&root, Some((root.join("b.md"), "#研究 #论文/实验".into())));
    assert_eq!(catalog.notes["#研究"].len(), 2);
    assert_eq!(catalog.notes.len(), 2);
    assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "#旧版");
}
