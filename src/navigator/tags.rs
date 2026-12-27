use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub(super) struct Catalog {
    notes: BTreeMap<String, Vec<String>>,
    pub active: Option<String>,
    partial: bool,
}
fn parse(text: &str) -> BTreeSet<String> {
    ranges(text)
        .into_iter()
        .map(|r| text[r].to_lowercase())
        .collect()
}
fn ranges(text: &str) -> Vec<Range<usize>> {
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
    let mut tags = Vec::new();
    for m in TAG.captures_iter(text) {
        let t = m.get(1).unwrap();
        while ignored.peek().is_some_and(|r| r.end <= t.start()) {
            ignored.next();
        }
        if !ignored.peek().is_some_and(|r| r.start < t.end()) {
            tags.push(t.range());
        }
    }
    tags
}
fn edit(text: &str, old: Option<&str>, new: &str, nl: &str) -> Result<String, &'static str> {
    if (!new.is_empty() || old.is_none()) && !parse(new).contains(new) {
        return Err("请输入单个标签，例如 #论文/实验");
    }
    if !new.is_empty() && parse(text).contains(new) {
        return Err("当前笔记已有该标签");
    }
    let mut next = String::with_capacity(text.len() + new.len());
    if let Some(old) = old {
        let mut start = 0;
        for r in ranges(text) {
            if text[r.clone()].to_lowercase() == old {
                next.push_str(&text[start..r.start]);
                next.push_str(new);
                start = r.end;
            }
        }
        if start == 0 {
            return Err("当前笔记没有该标签");
        }
        next.push_str(&text[start..]);
    } else {
        next.push_str(text);
        if !text.is_empty() {
            next.push_str(nl);
            next.push_str(nl);
        }
        next.push_str(new);
    }
    if !new.is_empty() && !parse(&next).contains(new) {
        return Err("标签会落在代码或隐藏区域，未修改笔记");
    }
    Ok(next)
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
        let mut tools = div().flex().gap_1().child(
            button("添加到本篇")
                .on_click(cx.listener(|s, _, w, cx| s.change_tag(TagAction::Add, w, cx))),
        );
        if self.nav.tags.active.is_some() {
            tools =
                tools
                    .child(button("本篇改名").on_click(
                        cx.listener(|s, _, w, cx| s.change_tag(TagAction::Rename, w, cx)),
                    ))
                    .child(button("从本篇移除").on_click(
                        cx.listener(|s, _, w, cx| s.change_tag(TagAction::Remove, w, cx)),
                    ));
        }
        div().child(row).child(tools)
    }
    pub(super) fn change_tag(&mut self, action: TagAction, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending
            || self.path != self.nav.origin
            || self.nav.root.as_ref() != self.tree.as_ref().map(|t| &t.root)
            || self.nav.root.is_none()
        {
            return;
        }
        let typed = format!(
            "#{}",
            self.nav
                .input
                .read(cx)
                .value()
                .trim()
                .trim_start_matches('#')
                .to_lowercase()
        );
        let selected = self.nav.tags.active.as_deref();
        let (old, new) = match action {
            TagAction::Add => (None, selected.unwrap_or(&typed)),
            TagAction::Rename => (selected, typed.as_str()),
            TagAction::Remove => (selected, ""),
        };
        let text = self.snapshot(cx);
        match edit(&text, old, new, self.newline) {
            Err(msg) => {
                self.nav.status = msg.into();
                cx.notify();
            }
            Ok(next) => {
                self.close_nav(w, cx);
                self.splice_doc(0..text.len(), &next, w, cx);
            }
        }
    }
}
pub(super) enum TagAction {
    Add,
    Rename,
    Remove,
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn safe_tag_changes() {
    assert!(edit("```rust\ncode", None, "#新", "\n").is_err());
    let added = edit("草稿", None, "#新", "\r\n").unwrap();
    assert_eq!(added, "草稿\r\n\r\n#新");
    let renamed = edit("前言 #新 #新年 \n`#新`", Some("#新"), "#旧", "\n").unwrap();
    assert_eq!(renamed, "前言 #旧 #新年 \n`#新`");
    assert_eq!(
        edit(&renamed, Some("#旧"), "", "\n").unwrap(),
        "前言  #新年 \n`#新`"
    );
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
