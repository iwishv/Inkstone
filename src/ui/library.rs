use super::*;
#[cfg(test)]
mod tests {
    use super::{Query, fs, scan};
    #[test]
    fn workspace_regex_preview() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("子")).unwrap();
        fs::write(root.join("子/a.md"), "开头\r\n任务42 任务3").unwrap();
        fs::write(root.join("b.txt"), "任务1").unwrap();
        fs::write(root.join(".hidden.md"), "任务4").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("b.txt"), root.join("link.md")).unwrap();
        let mut q = Query {
            root: root.clone(),
            find: "任务([0-9]+)".into(),
            paths: String::new(),
            semantic: false,
            replace: Some("第$1".into()),
            regex: true,
            case: false,
        };
        let r = scan(q.clone()).unwrap();
        assert_eq!(r.hits.len(), 3);
        assert_eq!(r.hits[1].line, 2);
        assert_eq!(r.batch.files.len(), 2);
        assert!(r.batch.files.iter().any(|f| f.new == "开头\r\n第42 第3"));
        assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "任务1");
        q.paths = "子/ -草稿".into();
        let scoped = scan(q.clone()).unwrap();
        assert_eq!(scoped.hits.len(), 2);
        assert_eq!(scoped.batch.files.len(), 1);
        q.paths = "-子/".into();
        assert_eq!(scan(q.clone()).unwrap().hits.len(), 1);
        q.paths.clear();
        q.semantic = true;
        assert!(scan(q.clone()).is_err());
        q.replace = None;
        q.regex = false;
        q.find = "todo".into();
        let related = scan(q.clone()).unwrap();
        assert_eq!(related.hits.len(), 2);
        assert!(related.batch.files.is_empty());
        q.replace = Some("第$1".into());
        q.semantic = false;
        q.regex = true;
        q.find = "[".into();
        assert!(scan(q.clone()).is_err());
        q.find = "任务".into();
        q.regex = false;
        assert!(
            scan(q)
                .unwrap()
                .batch
                .files
                .iter()
                .any(|f| f.new == "第$11")
        );
    }
}

#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    versions::TEST_BASE.set(base.join(".versions")).unwrap();
    let file = base.join("甲.md");
    let second = base.join("乙.txt");
    fs::write(&file, "测试甲").unwrap();
    fs::write(&second, "测试乙").unwrap();
    editor.update(cx, |s, cx| {
        s.tree = Some(Tree::open(base).unwrap());
        s.load(file.clone(), w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for i in 0..14 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                cx.update(|w, cx| {
                    if let Some(key) = match i {
                        0 => Some("cmd-shift-f"),
                        2 | 11 => Some("enter"),
                        5 => Some("cmd-shift-h"),
                        _ => None,
                    } {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!("library {i}: {}", s.library.status);
                        match i {
                            1 => {
                                assert!(s.library.open && !s.library.history);
                                s.library.replace = true;
                                s.library
                                    .query
                                    .update(cx, |v, cx| v.set_value("测试", w, cx));
                                s.library
                                    .replacement
                                    .update(cx, |v, cx| v.set_value("修改", w, cx));
                                s.library.query.update(cx, |v, cx| v.focus(w, cx));
                                cx.notify();
                            }
                            3 => {
                                assert_eq!(s.library.results.as_ref().unwrap().hits.len(), 2);
                                assert_eq!(fs::read_to_string(&file).unwrap(), "测试甲");
                                s.commit_search(false, w, cx);
                            }
                            4 => {
                                assert_eq!(s.snapshot(cx), "修改甲");
                                assert_eq!(fs::read_to_string(&second).unwrap(), "修改乙");
                                s.close_library(w, cx);
                            }
                            6 => {
                                assert!(s.library.history && s.library.open);
                                let old = fs::read_to_string(&s.library.versions[0]).unwrap();
                                s.library.preview = Some((s.snapshot(cx), old));
                                cx.notify();
                            }
                            7 => s.restore_version(w, cx),
                            8 => {
                                assert_eq!(s.snapshot(cx), "测试甲");
                                assert_eq!(fs::read_to_string(&file).unwrap(), "测试甲");
                                assert_eq!(versions::list(&file).unwrap().len(), 2);
                                s.show_library(false, w, cx);
                                s.commit_search(true, w, cx);
                                assert!(s.library.status.contains("已变更"));
                                assert_eq!(fs::read_to_string(&second).unwrap(), "修改乙");
                            }
                            9 => {
                                fs::write(file.with_file_name("资源.md"), "显存占用").unwrap();
                                s.library.replace = false;
                                s.library.semantic = true;
                                s.library
                                    .paths
                                    .update(cx, |v, cx| v.set_value(".md", w, cx));
                                s.library.query.update(cx, |v, cx| {
                                    v.set_value("GPU memory", w, cx);
                                    v.focus(w, cx);
                                });
                            }
                            13 => {
                                let r = s.library.results.as_ref().unwrap();
                                assert_eq!(r.hits[0].name, "资源.md");
                                assert!(r.batch.files.is_empty());
                                assert_eq!(fs::read_to_string(&file).unwrap(), "测试甲");
                                assert_eq!(fs::read_to_string(&second).unwrap(), "修改乙");
                                eprintln!("Read-only semantic search passed");
                            }
                            _ => {}
                        }
                    })
                })
                .unwrap();
            }
            drop(tmp);
            std::process::exit(0);
        })
        .detach();
}
use crate::agent::{
    batch::Batch,
    work::{self, Pending},
};
use regex::Regex;
use std::{fs, path::Path};

#[derive(Clone, PartialEq)]
struct Query {
    semantic: bool,
    paths: String,
    root: PathBuf,
    find: String,
    replace: Option<String>,
    regex: bool,
    case: bool,
}
struct Hit {
    name: String,
    line: usize,
    at: usize,
    excerpt: String,
}
struct Results {
    query: Query,
    hits: Vec<Hit>,
    batch: Batch,
    skipped: usize,
    limited: bool,
}
fn scan(q: Query) -> Result<Results, String> {
    if q.semantic && (q.replace.is_some() || q.regex || q.case || q.find.trim().is_empty()) {
        return Err("语义检索只支持非空文本，不支持替换".into());
    }
    let mut passages = vec![];
    if q.find.is_empty() {
        return Err("请输入要搜索的内容".into());
    }
    let re = editing::pattern(&q.find, q.regex, q.case).map_err(|_| "正则表达式有误")?;
    let mut dirs = vec![q.root.clone()];
    let paths = q.paths.to_lowercase().replace('\\', "/");
    let filters: Vec<_> = paths.split_whitespace().collect();
    if filters.contains(&"-") {
        return Err("请在减号后输入要排除的路径".into());
    }
    let mut out = Results {
        query: q.clone(),
        hits: vec![],
        batch: Batch {
            root: q.root.clone(),
            files: vec![],
        },
        skipped: 0,
        limited: false,
    };
    if q.replace.as_ref().is_some_and(|v| v.len() > 8192) {
        return Err("替换文字超过 8 KiB".into());
    }
    let mut budget = 32 * 1024 * 1024usize;
    let mut remaining = 20000;
    'walk: while let Some(dir) = dirs.pop() {
        if dir.canonicalize().ok().as_ref() != Some(&dir) {
            out.skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            out.skipped += 1;
            continue;
        };
        for entry in entries.flatten() {
            if remaining == 0 || budget == 0 {
                out.limited = true;
                break 'walk;
            }
            remaining -= 1;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
                continue;
            }
            if !kind.is_file() || !workspace::note(&path) {
                continue;
            }
            let Some(name) = path.strip_prefix(&q.root).ok().and_then(Path::to_str) else {
                continue;
            };
            let key = platform::relative_name(name).to_lowercase();
            if !filters.iter().all(|term| match term.strip_prefix('-') {
                Some(exclude) => !key.contains(exclude),
                None => key.contains(*term),
            }) {
                continue;
            }
            let Ok(text) = work::resolve(&q.root, name).and_then(|p| work::read(&p)) else {
                out.skipped += 1;
                continue;
            };
            budget = budget.saturating_sub(text.len());
            if q.semantic {
                let mut at = 0;
                for (line, raw) in text.split_inclusive('\n').enumerate() {
                    let mut rest = raw.trim_end_matches(['\r', '\n']);
                    let mut pos = at;
                    while !rest.is_empty() {
                        let end = rest.floor_char_boundary(rest.len().min(1800));
                        let excerpt = &rest[..end];
                        if !excerpt.trim().is_empty() {
                            if passages.len() >= 50000 || budget < name.len() + 128 {
                                out.limited = true;
                                break 'walk;
                            }
                            budget -= name.len() + 128;
                            passages.push((
                                Hit {
                                    name: name.into(),
                                    line: line + 1,
                                    at: pos,
                                    excerpt: excerpt.into(),
                                },
                                excerpt.to_lowercase(),
                            ));
                        }
                        rest = &rest[end..];
                        pos += end;
                    }
                    at += raw.len();
                }
                continue;
            }
            let first = out.hits.len();
            let mut prev = 0;
            let mut line = 1;
            for m in re.find_iter(&text) {
                if out.hits.len() >= 1000 {
                    out.limited = true;
                    break 'walk;
                }
                line += text[prev..m.start()].matches('\n').count();
                prev = m.start();
                let start = text.ceil_char_boundary(m.start().saturating_sub(60));
                let end = text.floor_char_boundary((m.start() + 125).min(text.len()));
                out.hits.push(Hit {
                    name: name.to_string(),
                    line,
                    at: m.start(),
                    excerpt: text[start..end].replace(['\r', '\n'], " "),
                });
            }
            if first != out.hits.len()
                && let Some(value) = &q.replace
            {
                let new = substitute(&re, &text, value, q.regex)?;
                if new != text {
                    budget = budget.saturating_sub(new.len());
                    out.batch.files.push(Pending {
                        root: q.root.clone(),
                        name: name.to_owned(),
                        old: Some(text),
                        new,
                    });
                }
            }
        }
    }
    if q.semantic {
        let query = q.find.trim().to_lowercase();
        let related =
            crate::agent::related::Related::build(&query, passages.iter().map(|(_, p)| p.as_str()));
        let mut ranked: Vec<_> = passages
            .into_iter()
            .filter_map(|(hit, p)| {
                let score = related.score(&p) + 100 * usize::from(p.contains(&query));
                (score > 0).then_some((score, hit))
            })
            .collect();
        ranked.sort_by(|(x, a), (y, b)| y.cmp(x).then(a.name.cmp(&b.name)).then(a.at.cmp(&b.at)));
        out.limited |= ranked.len() > 1000;
        out.hits = ranked.into_iter().take(1000).map(|(_, h)| h).collect();
        return Ok(out);
    }
    out.hits
        .sort_by(|a, b| a.name.cmp(&b.name).then(a.at.cmp(&b.at)));
    Ok(out)
}
fn substitute(re: &Regex, text: &str, value: &str, regex: bool) -> Result<String, String> {
    let mut result = String::new();
    let mut at = 0;
    for caps in re.captures_iter(text) {
        let m = caps.get(0).unwrap();
        result.push_str(&text[at..m.start()]);
        if regex {
            caps.expand(value, &mut result);
        } else {
            result.push_str(value);
        }
        if result.len() > 524288 {
            return Err("替换后超过单篇 512 KiB 限制".into());
        }
        at = m.end();
    }
    result.push_str(&text[at..]);
    if result.len() > 524288 {
        return Err("替换后超过单篇 512 KiB 限制".into());
    }
    Ok(result)
}

pub(crate) struct Panel {
    pub open: bool,
    history: bool,
    semantic: bool,
    query: Entity<InputState>,
    paths: Entity<InputState>,
    replacement: Entity<InputState>,
    regex: bool,
    case: bool,
    replace: bool,
    results: Option<Results>,
    status: String,
    task: Option<Task<()>>,
    path: Option<PathBuf>,
    versions: Vec<PathBuf>,
    compare: Option<usize>,
    preview: Option<(String, String)>,
    undo: Option<Batch>,
    focus: FocusHandle,
}

impl Panel {
    pub fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("搜索目录内的笔记")));
        let replacement = cx.new(|cx| {
            InputState::new(w, cx).placeholder(crate::locale::tr("替换为（留空删除匹配内容）"))
        });
        let paths = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder(crate::locale::tr("路径筛选（可选）  例如：论文/ .md -草稿"))
        });
        for input in [&query, &replacement, &paths] {
            cx.subscribe(input, |s, _, event: &InputEvent, cx| {
                if s.library.open && !s.library.history {
                    match event {
                        InputEvent::Change => s.library.invalidate(cx),
                        _ => {}
                    }
                }
            })
            .detach();
        }
        Self {
            open: false,
            history: false,
            semantic: false,
            query,
            paths,
            replacement,
            regex: false,
            case: false,
            replace: false,
            results: None,
            status: String::new(),
            task: None,
            path: None,
            versions: vec![],
            compare: None,
            preview: None,
            undo: None,
            focus: cx.focus_handle(),
        }
    }
    fn invalidate(&mut self, cx: &mut Context<Editor>) {
        self.task = None;
        self.results = None;
        self.status.clear();
        cx.notify();
    }
}
impl Editor {
    pub(crate) fn close_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.library.open = false;
        self.library.task = None;
        self.library.results = None;
        self.library.preview = None;
        w.focus(&self.focus);
        cx.notify();
    }
    pub(crate) fn show_library(&mut self, history: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.tools.close();
        let p = &mut self.library;
        p.open = true;
        p.history = history;
        p.preview = None;
        p.path = self.path.clone();
        p.versions.clear();
        p.compare = None;
        p.invalidate(cx);
        if history {
            w.focus(&p.focus);
            match p.path.as_ref().map(|path| versions::list(path)) {
                Some(Ok(files)) => {
                    if files.is_empty() {
                        p.status = "暂无历史版本。下次覆盖保存时会保留旧版。".into();
                    }
                    p.versions = files;
                }
                Some(Err(e)) => p.status = e.to_string(),
                None => p.status = "请先保存当前笔记".into(),
            }
        } else {
            if self.tree.is_none() {
                p.status = "请先打开笔记目录".into();
            }
            p.query.update(cx, |q, cx| q.focus(w, cx));
        }
    }
    fn directory_query(&self, cx: &App) -> Option<Query> {
        let p = &self.library;
        Some(Query {
            semantic: p.semantic,
            root: self.tree.as_ref()?.root.clone(),
            find: p.query.read(cx).value().to_string(),
            paths: p.paths.read(cx).value().to_string(),
            replace: p
                .replace
                .then(|| p.replacement.read(cx).value().to_string()),
            regex: p.regex,
            case: p.case,
        })
    }
    fn search_directory(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self.directory_query(cx) else {
            self.library.status = "请先打开笔记目录".into();
            cx.notify();
            return;
        };
        self.library.invalidate(cx);
        self.library.status = "正在搜索…".into();
        let task = cx.background_executor().spawn(async move { scan(query) });
        self.library.task = Some(cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = editor.update(cx, |s, cx| {
                let p = &mut s.library;
                match result {
                    Ok(r) => {
                        p.status = format!(
                            "{} 篇 · {} 处匹配 · 跳过 {} 篇{}",
                            r.hits
                                .iter()
                                .map(|h| &h.name)
                                .collect::<std::collections::HashSet<_>>()
                                .len(),
                            r.hits.len(),
                            r.skipped,
                            if r.limited {
                                " · 达到上限，请缩小范围"
                            } else {
                                ""
                            }
                        );
                        p.results = Some(r);
                    }
                    Err(e) => p.status = e,
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn commit_search(&mut self, undo: bool, w: &mut Window, cx: &mut Context<Self>) {
        let batch = if undo {
            self.library.undo.take()
        } else {
            let q = self.directory_query(cx);
            self.library
                .results
                .take()
                .filter(|r| !r.limited && Some(&r.query) == q.as_ref())
                .map(|r| r.batch)
        };
        let Some(batch) = batch else {
            self.library.status = "请重新搜索并预览".into();
            cx.notify();
            return;
        };
        match self.commit_files(&batch, undo, w, cx) {
            Ok(()) => {
                self.library.invalidate(cx);
                self.library.status = format!(
                    "已{} {} 篇笔记",
                    if undo { "撤销" } else { "替换" },
                    batch.files.len()
                );
                if !undo {
                    self.library.undo = Some(batch);
                }
            }
            Err(e) => {
                self.library.status = e;
                if undo {
                    self.library.undo = Some(batch);
                }
            }
        }
        cx.notify();
    }
    fn restore_version(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.library.compare.is_some() {
            return;
        }
        let p = &self.library;
        let (Some(path), Some((old, new))) = (&p.path, &p.preview) else {
            return;
        };
        if self.pending
            || self.path.as_ref() != Some(path)
            || self.dirty
            || self.snapshot(cx) != *old
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            self.library.status = "当前笔记已改变，请先保存再重新预览".into();
        } else if let Err(e) = versions::save(path, new, Some(old)) {
            self.library.status = e.to_string();
        } else {
            let text = new.clone();
            self.history.observe(&self.saved, &text);
            self.saved = text.clone();
            self.autosave.clear();
            self.restore_doc(text, 0, w, cx);
            self.dirty = false;
            self.close_library(w, cx);
            self.message = "已恢复历史版本，原版本已保留".into();
        }
        cx.notify();
    }
    pub(crate) fn library_panel(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let p = &self.library;
        let mut panel =
            div()
                .absolute()
                .right_0()
                .top(px(TITLE_HEIGHT))
                .bottom_0()
                .w((w.viewport_size().width - px(12.)).min(px(475.)))
                .occlude()
                .track_focus(&p.focus)
                .capture_action(cx.listener(|s, _: &gpui_component::input::Enter, w, cx| {
                    if s.library.history {
                        return;
                    }
                    let input = if s.library.query.read(cx).focus_handle(cx).is_focused(w) {
                        &s.library.query
                    } else if s.library.paths.read(cx).focus_handle(cx).is_focused(w) {
                        &s.library.paths
                    } else {
                        &s.library.replacement
                    };
                    if input.update(cx, |v, cx| v.marked_text_range(w, cx).is_some()) {
                        return;
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                    s.search_directory(cx);
                }))
                .flex()
                .flex_col()
                .p_4()
                .gap_2()
                .text_sm()
                .bg(ink::paper())
                .text_color(ink::text())
                .border_l_1()
                .border_color(ink::line())
                .shadow_lg()
                .child(
                    row()
                        .justify_between()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_lg().child(
                            if p.history {
                                crate::locale::tr("版本历史")
                            } else {
                                crate::locale::tr("目录搜索")
                            },
                        ))
                        .child(
                            button("关闭")
                                .on_click(cx.listener(|s, _, w, cx| s.close_library(w, cx))),
                        ),
                );
        let mut list = div()
            .id("library-items")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        if p.history {
            if let Some(path) = &p.path {
                panel = panel.child(
                    div()
                        .truncate()
                        .text_color(ink::muted())
                        .child(workspace::label(path)),
                );
            }
            if let Some((old, new)) = &p.preview {
                list = list.child(if p.compare.is_some() {
                    difference(old, new, ["− A", "+ B"])
                } else {
                    diff(old, new)
                });
                panel = panel.child(
                    row()
                        .child(button("‹ 版本列表").on_click(cx.listener(|s, _, _, cx| {
                            s.library.preview = None;
                            s.library.compare = None;
                            s.library.status.clear();
                            cx.notify();
                        })))
                        .when(p.compare.is_none(), |d| {
                            d.child(
                                button("确认恢复此版")
                                    .bg(ink::active())
                                    .on_click(cx.listener(|s, _, w, cx| s.restore_version(w, cx))),
                            )
                        }),
                );
            } else {
                for (i, file) in p.versions.iter().enumerate() {
                    list = list.child(
                        row()
                            .child(item("version", i).child(versions::label(file)).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    if let Some(file) = s.library.versions.get(i) {
                                        if let Some(a) = s.library.compare {
                                            if a == i {
                                                return;
                                            }
                                            let base = s.library.versions[a].clone();
                                            let file = file.clone();
                                            s.library.status = "正在对比…".into();
                                            s.library.task =
                                                Some(cx.spawn(async move |editor, cx| {
                                                    let labels = format!(
                                                        "A: {}   B: {}",
                                                        versions::label(&base),
                                                        versions::label(&file)
                                                    );
                                                    let result =
                                                        cx.background_executor()
                                                            .spawn(async move {
                                                                compare_pair(&base, &file)
                                                            })
                                                            .await;
                                                    let _ = editor.update(cx, |s, cx| {
                                                        if !s.library.open
                                                            || !s.library.history
                                                            || s.library.compare != Some(a)
                                                        {
                                                            return;
                                                        }
                                                        match result {
                                                            Ok(pair) => {
                                                                s.library.status = labels;
                                                                s.library.preview = Some(pair);
                                                            }
                                                            Err(e) => {
                                                                s.library.status = e.to_string()
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                }));
                                            cx.notify();
                                            return;
                                        }
                                        match fs::read_to_string(file) {
                                            Ok(text) => {
                                                s.library.preview = Some((s.snapshot(cx), text));
                                                s.library.status.clear();
                                            }
                                            Err(e) => s.library.status = e.to_string(),
                                        }
                                        cx.notify();
                                    }
                                }),
                            ))
                            .when(p.versions.len() > 1, |d| {
                                d.child(
                                    button(if p.compare == Some(i) {
                                        "取消"
                                    } else {
                                        "对比"
                                    })
                                    .id(("compare", i))
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| {
                                            let p = &mut s.library;
                                            p.task = None;
                                            p.compare = (p.compare != Some(i)).then_some(i);
                                            p.status = if p.compare.is_some() {
                                                format!(
                                                    "A: {} · 点击另一版本的时间进行对比",
                                                    versions::label(&p.versions[i])
                                                )
                                            } else {
                                                String::new()
                                            };
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    );
                }
            }
        } else {
            panel = panel
                .child(Input::new(&p.query))
                .child(Input::new(&p.paths))
                .child(
                    row()
                        .child(switch("Aa", p.case).on_click(cx.listener(|s, _, _, cx| {
                            s.library.semantic = false;
                            s.library.case ^= true;
                            s.library.invalidate(cx);
                        })))
                        .child(switch(".*", p.regex).on_click(cx.listener(|s, _, _, cx| {
                            s.library.semantic = false;
                            s.library.regex ^= true;
                            s.library.invalidate(cx);
                        })))
                        .child(
                            switch("语义", p.semantic).on_click(cx.listener(|s, _, _, cx| {
                                let p = &mut s.library;
                                p.semantic ^= true;
                                p.replace = false;
                                p.regex = false;
                                p.case = false;
                                p.invalidate(cx);
                            })),
                        )
                        .child(switch("批量替换", p.replace).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.library.semantic = false;
                                s.library.replace ^= true;
                                s.library.invalidate(cx);
                            },
                        )))
                        .child(
                            button("搜索")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, _, cx| s.search_directory(cx))),
                        ),
                );
            if p.replace {
                panel = panel.child(Input::new(&p.replacement));
            }
            if let Some(r) = &p.results {
                if p.replace && !r.limited && !r.batch.files.is_empty() {
                    panel = panel.child(
                        row()
                            .child(format!("将更改 {} 篇笔记", r.batch.files.len()))
                            .child(button("确认批量替换").text_color(ink::danger()).on_click(
                                cx.listener(|s, _, w, cx| s.commit_search(false, w, cx)),
                            )),
                    );
                    for f in &r.batch.files {
                        list = list
                            .child(
                                div()
                                    .pt_2()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(f.name.clone()),
                            )
                            .child(diff(f.old.as_deref().unwrap_or(""), &f.new));
                    }
                } else {
                    for (i, h) in r.hits.iter().enumerate() {
                        list = list.child(
                            item("hit", i)
                                .child(
                                    div()
                                        .text_color(ink::accent())
                                        .truncate()
                                        .child(format!("{} · 第 {} 行", h.name, h.line)),
                                )
                                .child(div().truncate().child(h.excerpt.clone()))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    let Some(r) = s.library.results.as_ref() else {
                                        return;
                                    };
                                    let Some(h) = r.hits.get(i) else { return };
                                    let mut q = r.query.clone();
                                    if q.semantic {
                                        q.find = h.excerpt.chars().take(80).collect();
                                        q.case = true;
                                    }
                                    let at = h.at;
                                    if s.tree.as_ref().is_none_or(|t| t.root != q.root) {
                                        return;
                                    }
                                    let Ok(path) = work::resolve(&q.root, &h.name) else {
                                        return;
                                    };
                                    s.close_library(w, cx);
                                    s.load(path.clone(), w, cx);
                                    if s.path.as_ref() == Some(&path) {
                                        s.locate(q.find, q.regex, q.case, at, w, cx);
                                    }
                                })),
                        );
                    }
                }
            }
            if p.undo
                .as_ref()
                .is_some_and(|b| self.tree.as_ref().is_some_and(|t| t.root == b.root))
            {
                panel = panel.child(
                    button("撤销上次批量替换")
                        .on_click(cx.listener(|s, _, w, cx| s.commit_search(true, w, cx))),
                );
            }
        }
        panel
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(p.status.clone()),
            )
            .child(list)
    }
}
fn row() -> Div {
    div().flex().items_center().gap_2().flex_shrink_0()
}
fn switch(label: &'static str, on: bool) -> Stateful<Div> {
    button(label).when(on, |d| d.bg(ink::active()))
}
fn item(kind: &'static str, i: usize) -> Stateful<Div> {
    div()
        .id((kind, i))
        .p_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|d| d.bg(ink::hover()))
}
#[cfg(test)]
mod comparison_tests {
    use super::compare_pair;
    use std::fs;
    #[test]
    fn compare_two_snapshots_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::write(&a, "旧稿").unwrap();
        fs::write(&b, "新版").unwrap();
        assert_eq!(
            compare_pair(&a, &b).unwrap(),
            ("旧稿".to_string(), "新版".to_string())
        );
        assert_eq!(fs::read_to_string(&a).unwrap(), "旧稿");
    }
}
fn compare_pair(a: &Path, b: &Path) -> std::io::Result<(String, String)> {
    Ok((fs::read_to_string(a)?, fs::read_to_string(b)?))
}
fn diff(old: &str, new: &str) -> Div {
    difference(old, new, ["− 当前", "+ 变更后"])
}
fn difference(old: &str, new: &str, labels: [&'static str; 2]) -> Div {
    let start = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let tail = old[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let mut d = div().p_2().rounded_md().bg(ink::sidebar());
    if old == new {
        return d.child(crate::locale::tr("内容相同"));
    }
    for (label, text, color) in [
        (labels[0], old, ink::danger()),
        (labels[1], new, ink::accent()),
    ] {
        let line_start = text[..start].rfind('\n').map_or(0, |n| n + 1);
        let line_end = text.len() - tail + text[text.len() - tail..].find('\n').unwrap_or(tail);
        let part = &text[line_start..line_end];
        let snippet = if part.is_empty() { "（空）" } else { part };
        d = d
            .child(
                div()
                    .text_xs()
                    .text_color(color)
                    .child(crate::locale::tr(label)),
            )
            .child(div().child(snippet.to_owned()));
    }
    d
}
