use super::*;
use serde::{Deserialize, Serialize};
#[derive(Deserialize)]
#[serde(tag = "tool", rename_all = "lowercase")]
pub(super) enum Proposal {
    Search { name: String },
    Read { name: String },
    Write { name: String, content: String },
}
impl Agent {
    pub(super) fn proposal(&self) -> Option<Proposal> {
        let (q, r) = self.history.last()?;
        if !q.starts_with("/工具 ") {
            return None;
        }
        serde_json::from_str(
            r.trim()
                .trim_start_matches("```json")
                .trim_end_matches("```"),
        )
        .ok()
    }
}
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path},
};
#[derive(Clone, Serialize, Deserialize)]
struct Session {
    #[serde(default)]
    pinned: bool,
    title: String,
    turns: Vec<(String, String)>,
    provider: usize,
    model: String,
}
fn session_title(question: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let text = question.trim().trim_start_matches("/工具 ").trim();
    let text = [
        "请你帮我",
        "能不能帮我",
        "麻烦帮我",
        "请帮我",
        "帮我",
        "请你",
    ]
    .iter()
    .find_map(|p| text.strip_prefix(p))
    .unwrap_or(text);
    let phrase = text
        .split(['。', '！', '？', '\n', '?', '!'])
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("新对话");
    let compact = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.graphemes(true);
    let mut title = chars.by_ref().take(24).collect::<String>();
    if chars.next().is_some() {
        title.push('…');
    }
    title
}

impl Session {
    fn branch(&self, index: usize) -> Option<Self> {
        let turns = self.turns.get(..=index)?;
        Some(Self {
            pinned: false,
            title: format!("分支 · {}", session_title(&turns.last()?.0)),
            turns: turns.to_vec(),
            provider: self.provider,
            model: self.model.clone(),
        })
    }
}

#[derive(Clone)]
pub(crate) struct Pending {
    pub root: PathBuf,
    pub name: String,
    pub old: Option<String>,
    pub new: String,
}
#[derive(Default)]
pub(super) struct Work {
    pub(super) project: super::workflow::Project,
    pub(super) pending_call: Option<super::mcp::Call>,
    tool_result: Option<String>,
    tool_task: Option<Task<()>>,
    sessions: Vec<Session>,
    active: Option<usize>,
    pub drawer: bool,
    pub query: Option<Entity<InputState>>,
    pub(super) history_input: Option<Entity<InputState>>,
    filter: String,
    history_rows: std::cell::OnceCell<Vec<usize>>,
    results: Vec<String>,
    pub inline: bool,
    pub pieces: Vec<super::diff::Piece>,
    pub part: usize,
}
// Model names are hints only. Never route a document to an unselected provider.
fn lightweight(model: &str) -> bool {
    let name = model.to_ascii_lowercase();
    let mut fast = false;
    for part in name.split(|c: char| !c.is_ascii_alphanumeric()) {
        match part {
            "reasoning" | "reasoner" | "thinking" | "r1" | "o1" | "o3" | "o4" => return false,
            "nano" | "mini" | "flash" | "haiku" | "lite" | "instant" => fast = true,
            _ => {}
        }
    }
    fast
}
fn archive() -> Option<PathBuf> {
    Config::file().map(|p| p.with_file_name("conversations.json"))
}
impl Work {
    pub(super) fn can_branch(&self, index: usize) -> bool {
        self.active
            .and_then(|i| self.sessions.get(i))
            .is_some_and(|s| index < s.turns.len())
    }

    pub(super) fn toggle_history(&mut self, w: &mut Window, cx: &mut Context<Editor>) {
        self.drawer = !(self.drawer && self.history_input.is_some());
        self.filter.clear();
        self.history_rows.take();
        self.history_input = self.drawer.then(|| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(crate::locale::tr("标题、模型、对话内容或新名称"))
            })
        });
    }

    fn matching_sessions(&self) -> Vec<usize> {
        let key = self.filter.trim().to_lowercase();
        let matches = |text: &str| text.to_lowercase().contains(&key);
        let mut ids: Vec<_> = (0..self.sessions.len())
            .rev()
            .filter(|&i| {
                let s = &self.sessions[i];
                key.is_empty()
                    || matches(&s.title)
                    || matches(&s.model)
                    || s.turns.iter().any(|(q, a)| matches(q) || matches(a))
            })
            .collect();
        // Sort the view only: active and the row actions use archive indices.
        ids.sort_by_key(|&i| !self.sessions[i].pinned);
        ids
    }

    pub fn load() -> Self {
        let sessions = archive()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            sessions,
            ..Default::default()
        }
    }
    fn persist(&mut self) -> Result<(), String> {
        self.history_rows.take();
        if let Some(path) = archive() {
            fs::create_dir_all(path.parent().unwrap()).map_err(|_| "无法创建会话目录")?;
            document::save(&path, &serde_json::to_string(&self.sessions).unwrap())
                .map_err(|_| "无法保存会话")?;
        }
        Ok(())
    }
    pub fn reset(&mut self) {
        self.pending_call = None;
        self.tool_result = None;
        self.tool_task = None;
        self.active = None;
        self.drawer = false;
        self.results.clear();
        self.query = None;
        self.history_input = None;
        self.filter.clear();
        self.history_rows.take();
        self.inline = false;
        self.pieces.clear();
        self.part = 0;
    }
    pub fn record(&mut self, history: &[(String, String)], config: &Config) -> Result<(), String> {
        let i = *self.active.get_or_insert_with(|| {
            self.sessions.push(Session {
                pinned: false,
                title: session_title(&history[0].0),
                turns: vec![],
                provider: config.provider,
                model: config.profile().models[config.model].clone(),
            });
            self.sessions.len() - 1
        });
        self.sessions[i].turns = history.to_vec();
        self.sessions[i].provider = config.provider;
        self.sessions[i].model = config.profile().models[config.model].clone();
        self.persist()
    }
    pub fn review(&mut self, old: &str, new: &str) {
        self.pieces = super::diff::align(old, new);
        self.part = self.pieces.iter().position(|p| p.changed()).unwrap_or(0);
    }
}
pub(crate) fn resolve(root: &Path, name: &str) -> Result<PathBuf, String> {
    let p = Path::new(name);
    if !workspace::note(p)
        || p.is_absolute()
        || p.components()
            .any(|c| !matches!(c,Component::Normal(x) if !x.to_string_lossy().starts_with('.')))
    {
        return Err("仅支持目录内非隐藏的 Markdown 或文本文件".into());
    }
    let path = root.join(p);
    if path.parent().and_then(|p| p.canonicalize().ok()).as_deref() != path.parent()
        || fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file())
    {
        return Err("路径不存在或包含链接".into());
    }
    Ok(path)
}
pub(crate) fn read(path: &Path) -> Result<String, String> {
    read_bounded(path, 524288)
}
pub(super) fn read_bounded(path: &Path, limit: usize) -> Result<String, String> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    let f = options.open(path).map_err(|_| "无法打开笔记")?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err("只能读取普通文件".into());
    }
    let mut text = String::new();
    f.take(limit as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "笔记不是 UTF-8 文本")?;
    if text.len() > limit {
        return Err("单个笔记超过 512 KB".into());
    }
    Ok(text)
}
fn search(root: &Path, term: &str) -> Vec<String> {
    let mut todo = vec![root.to_owned()];
    let mut out = vec![];
    let mut budget = 3000;
    while let Some(dir) = todo.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if budget == 0 || out.len() >= 40 {
                return out;
            }
            budget -= 1;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                todo.push(path);
                continue;
            }
            if !kind.is_file() || !workspace::note(&path) {
                continue;
            }
            let name =
                crate::platform::relative_name(&path.strip_prefix(root).unwrap().to_string_lossy());
            if name.contains(term) || read(&path).is_ok_and(|s| s.contains(term)) {
                out.push(name);
            }
        }
    }
    out
}
impl Pending {
    pub(super) fn commit(&self) -> Result<(), String> {
        let path = resolve(&self.root, &self.name)?;
        if let Some(old) = &self.old {
            return crate::versions::save(&path, &self.new, Some(old))
                .map_err(|_| "文件已变更或不可写，请重新预览".into());
        }
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|_| "无法创建笔记")?;
        tmp.write_all(self.new.as_bytes()).map_err(|_| "写入失败")?;
        tmp.persist_noclobber(path)
            .map_err(|_| "已有同名文件或无法写入")?;
        Ok(())
    }
}

impl Editor {
    pub(super) fn fork_chat(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let a = self.ai();
        if a.running.is_some() || a.change.is_some() || a.plan.is_some() {
            return;
        }
        let Some(branch) = a
            .work
            .active
            .and_then(|i| a.work.sessions.get(i))
            .and_then(|session| session.branch(index))
        else {
            return;
        };
        let id = a.work.sessions.len();
        a.work.sessions.push(branch);
        if let Err(error) = a.work.persist() {
            a.work.sessions.pop();
            a.status = error;
        } else {
            a.history.truncate(index + 1);
            a.evidence.clear();
            a.work.active = Some(id);
            a.scope = Scope::None;
            a.edit = false;
            a.menu = None;
            a.status = "已创建分支 · 原对话保留在历史中".into();
            a.scroll.scroll_to_bottom();
            a.prompt.update(cx, |v, cx| v.focus(w, cx));
        }
        cx.notify();
    }

    pub(super) fn decide(&mut self, accept: bool, w: &mut Window, cx: &mut Context<Self>) {
        let a = self.ai();
        let p = &mut a.work;
        let Some(piece) = p.pieces.get_mut(p.part) else {
            return;
        };
        piece.keep = !accept;
        p.part += 1;
        while p.pieces.get(p.part).is_some_and(|p| !p.changed()) {
            p.part += 1;
        }
        if p.part >= p.pieces.len() {
            self.accept_ai(w, cx);
        }
        cx.notify();
    }

    pub(super) fn preview_write(&self, name: &str) -> Result<Pending, String> {
        let root = self.tree.as_ref().ok_or("请打开目录")?.root.clone();
        let path = resolve(&root, name)?;
        if self.path.as_ref() == Some(&path) || self.tabs.contains(&path) {
            return Err("目标正在编辑，请用改写或先关闭该笔记".into());
        }
        let old = if path.exists() {
            Some(read(&path)?)
        } else {
            None
        };
        let new = self
            .agent
            .as_ref()
            .unwrap()
            .history
            .last()
            .ok_or("请先生成回复")?
            .1
            .clone();
        Ok(Pending {
            root,
            name: name.into(),
            old,
            new,
        })
    }
}

impl Editor {
    pub(super) fn work_panel(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let work = &a.work;
        let mut list = div().w_full().flex().flex_col().gap_2().text_sm();
        if work.history_input.is_none() {
            let query = work.query.as_ref().unwrap();
            list = list
                .child(self.task_list(cx))
                .child(self.skill_list(cx))
                .child(crate::locale::tr(
                    "搜索笔记，或输入 MCP 服务名 [工具名 JSON参数]",
                ))
                .child(Input::new(query).w_full())
                .child(self.mcp_controls(cx))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .child(button("搜索笔记").on_click(cx.listener(|s, _, _, cx| {
                            let Some(root) = s.tree.as_ref().map(|t| t.root.clone()) else {
                                s.ai().status = "请先打开目录".into();
                                cx.notify();
                                return;
                            };
                            let a = s.ai();
                            let q = a.work.query.as_ref().unwrap().read(cx).value().to_string();
                            a.status = "搜索中…".into();
                            cx.notify();
                            let task = cx
                                .background_executor()
                                .spawn(async move { search(&root, &q) });
                            cx.spawn(async move |s, cx| {
                                let results = task.await;
                                let _ = s.update(cx, |s, cx| {
                                    let a = s.ai();
                                    a.status = format!("找到 {} 条 · 最多 40 条", results.len());
                                    a.work.results = results;
                                    cx.notify();
                                });
                            })
                            .detach();
                        })))
                        .child(button("回复写入文件").on_click(cx.listener(|s, _, _, cx| {
                            let name = s
                                .ai()
                                .work
                                .query
                                .as_ref()
                                .unwrap()
                                .read(cx)
                                .value()
                                .to_string();
                            match s.preview_write(name.trim()) {
                                Ok(p) => s.ai().review_write(p),
                                Err(e) => s.ai().status = e,
                            }
                            cx.notify();
                        }))),
                );
            for (i, name) in work.results.iter().enumerate() {
                let name = name.clone();
                list = list.child(
                    div()
                        .id(("attach", i))
                        .cursor_pointer()
                        .text_color(ink::accent())
                        .child(format!("+ {name}"))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let a = s.ai();
                            a.prompt.update(cx, |v, cx| {
                                let text = format!("{} @{{{name}}} ", v.value());
                                v.set_value(text, w, cx);
                            });
                            a.work.drawer = false;
                            a.status.clear();
                            cx.notify();
                        })),
                );
            }
            list = list
                .child(crate::locale::tr("智能补全 · 点击选择模型或再次点击关闭"))
                .child(button(if self.prediction.extended{"✓ 跨段与多候选"}else{"开启跨段与多候选"}).on_click(cx.listener(|s,_,_,cx|{
                    s.cancel_ai_hint();s.prediction.cache.clear();s.prediction.extended=!s.prediction.extended;cx.notify();
                })))
                .when(self.prediction.extended,|d|d.child(div().text_xs().child(crate::locale::tr("Ctrl+[ / Ctrl+] 切换 · ↵ 代表另起一段。每次最多 3 个候选，可能增加输出费用。"))))
                .child(div().text_xs().text_color(ink::muted()).child(
                "发送光标前后最多 1200 字节，仅本次运行有效。Tab 全部接受，Shift+Tab 分步接受。",
            ));
            list = list
                .child(
                    button(if self.prediction.paper {
                        "✓ 论文上下文"
                    } else {
                        "启用论文上下文"
                    })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.cancel_ai_hint();
                        s.prediction.cache.clear();
                        s.prediction.paper = !s.prediction.paper;
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child(crate::locale::tr(
                            "开启后另附本文标题、章节和相邻段落片段，最多 1600 字节。",
                        )),
                );
            let mut choices = Vec::new();
            for (i, p) in a.config.profiles.iter().enumerate() {
                for (j, m) in p.models.iter().enumerate() {
                    choices.push((lightweight(m), i, j, m, p));
                }
            }
            choices.sort_by_key(|(fast, ..)| !fast);
            for (fast, i, j, m, p) in choices {
                let key = (i, m.clone(), p.base.clone());
                let enabled = self.prediction.model.as_ref() == Some(&key);
                list = list.child(
                    div()
                        .id(("complete", i * 10000 + j))
                        .cursor_pointer()
                        .text_color(ink::accent())
                        .child(format!(
                            "{}{} · {}{}",
                            if enabled { "✓ " } else { "" },
                            SERVICES[i].0,
                            m,
                            if fast { " · 轻量推荐" } else { "" }
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.cancel_ai_hint();
                            s.prediction.cache.clear();
                            s.prediction.model = (!enabled).then(|| key.clone());
                            s.ai().status = if enabled {
                                "补全已关闭"
                            } else {
                                "已开启补全 · Tab 接受，Esc 取消"
                            }
                            .into();
                            cx.notify();
                        })),
                );
            }
        } else if let Some(input) = &work.history_input {
            // Avoid scanning message bodies on every redraw of the input.
            let ids = work.history_rows.get_or_init(|| work.matching_sessions());
            list = list
                .child(Input::new(input).w_full())
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .child(button("搜索会话").on_click(cx.listener(|s, _, _, cx| {
                            let work = &mut s.ai().work;
                            if let Some(input) = &work.history_input {
                                work.filter = input.read(cx).value().trim().to_owned();
                                work.history_rows.take();
                            }
                            cx.notify();
                        })))
                        .child(button("清空搜索").on_click(cx.listener(|s, _, w, cx| {
                            let work = &mut s.ai().work;
                            work.filter.clear();
                            work.history_rows.take();
                            if let Some(input) = &work.history_input {
                                input.update(cx, |v, cx| v.set_value("", w, cx));
                            }
                            cx.notify();
                        })))
                        .child(button("返回对话").on_click(cx.listener(|s, _, w, cx| {
                            s.ai().work.toggle_history(w, cx);
                            cx.notify();
                        }))),
                )
                .child(format!("{} 条会话 · 点标题恢复", ids.len()))
                .child(crate::locale::tr("上方输入框填写新名称后点重命名"));
            for &i in ids {
                let session = &work.sessions[i];
                list = list.child(
                    div()
                        .id(("session", i))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("resume")
                                .cursor_pointer()
                                .text_color(ink::accent())
                                .child(format!(
                                    "{}{} · {} · {} 轮",
                                    if work.active == Some(i) {
                                        "当前 · "
                                    } else {
                                        ""
                                    },
                                    session.title,
                                    session.model,
                                    session.turns.len()
                                ))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    let a = s.ai();
                                    let saved = a.work.sessions[i].clone();
                                    let Some(j) =
                                        a.config.profiles.get(saved.provider).and_then(|p| {
                                            p.models.iter().position(|m| m == &saved.model)
                                        })
                                    else {
                                        a.status = "请先配置原模型".into();
                                        cx.notify();
                                        return;
                                    };
                                    a.reset_document(w, cx);
                                    a.config.provider = saved.provider;
                                    a.config.model = j;
                                    a.history = saved.turns;
                                    a.evidence.clear();
                                    a.work.active = Some(i);
                                    a.scroll.scroll_to_bottom();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .child(
                                    button(if session.pinned {
                                        "取消置顶"
                                    } else {
                                        "置顶"
                                    })
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| {
                                            let a = s.ai();
                                            a.work.sessions[i].pinned ^= true;
                                            if let Err(e) = a.work.persist() {
                                                a.work.sessions[i].pinned ^= true;
                                                a.status = e;
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(button("重命名").on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        let a = s.ai();
                                        let name = a
                                            .work
                                            .history_input
                                            .as_ref()
                                            .unwrap()
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_owned();
                                        if !name.is_empty() {
                                            a.work.sessions[i].title = name;
                                            a.status = a.work.persist().err().unwrap_or_default();
                                        } else {
                                            a.status = "请先填写名称".into();
                                        }
                                        cx.notify();
                                    },
                                )))
                                .child(button("删除会话").text_color(ink::danger()).on_click(
                                    cx.listener(move |s, _, _, cx| {
                                        let a = s.ai();
                                        a.work.sessions.remove(i);
                                        if a.work.active == Some(i) {
                                            a.history.clear();
                                            a.evidence.clear();
                                            a.work.active = None;
                                        } else if let Some(n) = &mut a.work.active
                                            && *n > i
                                        {
                                            *n -= 1;
                                        }
                                        a.status = a.work.persist().err().unwrap_or_default();
                                        cx.notify();
                                    }),
                                )),
                        ),
                );
            }
        }
        div().flex_1().min_h_0().w_full().child(
            div()
                .id(if work.history_input.is_some() {
                    "work-history"
                } else {
                    "work-tools"
                })
                .size_full()
                .overflow_y_scroll()
                .child(list),
        )
    }
}
impl Editor {
    fn mcp_controls(&self, cx: &mut Context<Self>) -> Div {
        let work = &self.agent.as_ref().unwrap().work;
        let mut view = div().flex().flex_col().gap_1().text_xs();
        if work.tool_task.is_some() {
            return view.child(crate::locale::tr("MCP 正在执行…"));
        }
        if let Some(call) = &work.pending_call {
            return view
                .child(crate::locale::tr(
                    "仅确认可信程序。外部工具可能联网、修改文件，不能由墨页撤销。",
                ))
                .child(call.preview())
                .child(
                    button("确认执行以上请求").on_click(cx.listener(|s, _, _, cx| {
                        let Some(call) = s.ai().work.pending_call.take() else {
                            return;
                        };
                        let job = cx.background_executor().spawn(async move { call.run() });
                        s.ai().work.tool_task = Some(cx.spawn(async move |editor, cx| {
                            let result = job.await;
                            let _ = editor.update(cx, |s, cx| {
                                let Some(a) = s.agent.as_mut() else { return };
                                a.work.tool_task = None;
                                match result {
                                    Ok(text) => {
                                        a.work.tool_result = Some(text);
                                        a.status = "MCP 返回结果 · 未发送给模型".into()
                                    }
                                    Err(e) => a.status = e,
                                }
                                cx.notify();
                            });
                        }));
                        cx.notify();
                    })),
                )
                .child(button("取消调用").on_click(cx.listener(|s, _, _, cx| {
                    s.ai().work.pending_call = None;
                    cx.notify();
                })));
        }
        view = view.child(button("预览 MCP 请求").on_click(cx.listener(|s, _, _, cx| {
            let a = s.ai();
            let q = a.work.query.as_ref().unwrap().read(cx).value();
            let config = Config::file().map(|p| p.with_file_name("mcp.json"));
            let result = config
                .ok_or_else(|| "无配置目录".to_string())
                .and_then(|p| {
                    let body =
                        fs::read_to_string(&p).map_err(|_| format!("请先配置 {}", p.display()))?;
                    super::mcp::Call::prepare(&body, &q)
                });
            match result {
                Ok(call) => {
                    a.work.pending_call = Some(call);
                    a.work.tool_result = None;
                    a.status = "尚未运行".into()
                }
                Err(e) => a.status = e,
            }
            cx.notify();
        })));
        if let Some(text) = &work.tool_result {
            view = view
                .child(
                    div()
                        .id("mcp-result")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .child(text.clone()),
                )
                .child(
                    button("附到对话 · 不附目录").on_click(cx.listener(|s, _, _, cx| {
                        let a = s.ai();
                        if a.attachments.len() >= 5 || a.loading_files.is_some() {
                            a.status = "请先处理已有附件".into();
                        } else if let Some(text) = a.work.tool_result.take() {
                            a.attachments
                                .push(super::attachments::Attachment::reference(
                                    "MCP 工具结果".into(),
                                    text,
                                ));
                            a.work.drawer = false;
                            a.edit = false;
                            a.scope = Scope::None;
                            a.status = "已附加，发送前请核对内容".into();
                        }
                        cx.notify();
                    })),
                )
                .child(button("丢弃结果").on_click(cx.listener(|s, _, _, cx| {
                    s.ai().work.tool_result = None;
                    cx.notify();
                })));
        }
        view
    }
}
#[cfg(test)]
mod tests {
    use super::{Pending, Work, fs};
    fn references(root: Option<&std::path::Path>, question: &str) -> Result<String, String> {
        super::super::references::collect(root, question, "", None)
    }
    #[test]
    fn sessions_round_trip() {
        let mut w = Work::default();
        let mut c = super::Config::default();
        c.profiles[0].models.push("test".into());
        let turns = vec![("问".to_string(), "答".to_string())];
        w.sessions.push(super::Session {
            pinned: true,
            title: "会话".into(),
            turns: turns.clone(),
            provider: 0,
            model: c.profiles[0].models[0].clone(),
        });
        let data = serde_json::to_string(&w.sessions).unwrap();
        let sessions: Vec<super::Session> = serde_json::from_str(&data).unwrap();
        assert_eq!(sessions[0].turns, turns);
        assert!(sessions[0].pinned);
        let mut original = sessions[0].clone();
        original.turns.push(("后续".into(), "答复".into()));
        let branch = original.branch(0).unwrap();
        assert_eq!(branch.turns, turns);
        assert!(!branch.pinned);
        assert_eq!(original.turns.len(), 2);
        assert!(original.branch(2).is_none());
    }

    #[test]
    fn offline_names() {
        assert_eq!(
            super::session_title(" 请帮我整理  论文。然后翻译"),
            "整理 论文"
        );
        assert_eq!(super::session_title("帮我"), "新对话");
        assert_eq!(
            super::session_title(&"🍎".repeat(25)),
            format!("{}…", "🍎".repeat(24))
        );
    }
    #[test]
    fn legacy_archive_search_preserves_indices_and_pin_order() {
        let mut w = Work::default();
        w.sessions = serde_json::from_str(
            r#"[
            {"title":"论文","turns":[["问题","HexPlane"]],"provider":0,"model":"mini"},
            {"title":"草稿","turns":[["HexPlane","回答"]],"provider":0,"model":"other"},
            {"title":"新对话","turns":[],"provider":0,"model":"mini"}
        ]"#,
        )
        .unwrap();
        assert_eq!(w.matching_sessions(), [2, 1, 0]);
        w.sessions[0].pinned = true;
        assert_eq!(w.matching_sessions(), [0, 2, 1]);
        for (q, ids) in [
            (" hexplane ", vec![0, 1]),
            ("论文", vec![0]),
            ("MINI", vec![0, 2]),
            ("未命中", vec![]),
        ] {
            w.filter = q.into();
            assert_eq!(w.matching_sessions(), ids);
        }
        assert_eq!(w.sessions[0].title, "论文");
    }
    #[test]
    fn scoped_notes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let p = root.join("A.md");
        fs::write(&p, "甲").unwrap();
        fs::write(root.join("B B.md"), "乙").unwrap();
        let reply = references(Some(&root), "对比 @A.md 和 @{B B.md}").unwrap();
        assert!(reply.contains("甲") && reply.contains("乙"));
        assert!(references(Some(&root), "@{../outside.md}").is_err());
        #[cfg(unix)]
        std::os::unix::fs::symlink(&p, root.join("link.md")).unwrap();
        assert!(references(Some(&root), "@link.md").is_err());
        let mut change = Pending {
            root,
            name: "A.md".into(),
            old: None,
            new: "新".into(),
        };
        assert!(change.commit().is_err());
        change.old = Some("过期".into());
        assert!(change.commit().is_err());
        change.old = Some("甲".into());
        change.commit().unwrap();
        assert_eq!(fs::read_to_string(p).unwrap(), "新");
    }
    #[test]
    fn paragraphs() {
        let mut w = Work::default();
        w.review("甲\n\n乙\n\n丙", "甲\n\n丁\n\n戊");
        assert_eq!(w.part, 2);
        assert_eq!(w.pieces.len(), 5);
    }
}
