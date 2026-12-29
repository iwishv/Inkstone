use super::*;
mod config;
mod references;
mod request;
mod review;
mod skills;
mod tasks;
mod vision;
mod workflow;
use config::{CHATGPT, Config, OPENAI_API, Profile, SERVICES};
use std::time::Duration;
mod accounts;
mod badge;
pub(crate) use badge::ModelBadge;
mod attachments;
pub(crate) mod batch;
mod codex;
mod context;
mod diff;
mod folder;
mod journal;
mod knowledge;
mod mcp;
pub(crate) mod related;
#[cfg(feature = "layout-test")]
mod test_window;
pub(crate) mod translation;
mod transport;
mod ui;
mod usage;
pub(crate) mod work;
#[cfg(feature = "layout-test")]
pub(super) use test_window::smoke;

pub(crate) use transport::Event as PredictionEvent;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Agent,
    Folder,
    Knowledge,
    None,
    Selection,
    Document,
}
struct Target {
    buffer: tabs::split::Buffer,
    text: String,
    range: Range<usize>,
}
struct Change {
    target: Target,
    #[cfg(feature = "layout-test")]
    reply: String,
}
struct Running {
    sources: Option<batch::Sources>,
    id: u64,
    stop: async_channel::Sender<()>,
    question: String,
    target: Option<Target>,
    reply: String,
}
#[derive(Clone, Copy, PartialEq)]
enum ChatMenu {
    Models,
    Options,
}
pub(super) struct Agent {
    return_to: Option<(bool, Scope, bool, Entity<InputState>)>,
    pinned: Option<Target>,
    dialogue: Vec<(String, String)>,
    knowledge: knowledge::Cache,
    evidence: Vec<(String, String)>,
    expanded: Option<usize>,
    selected: std::collections::BTreeSet<String>,
    review_file: usize,
    plan: Option<batch::Batch>,
    journal: journal::Journal,
    attachments: Vec<attachments::Attachment>,
    loading_files: Option<Task<()>>,
    usage: usage::Usage,
    reviews: Vec<Vec<diff::Piece>>,
    menu: Option<ChatMenu>,
    catalog: Option<Task<()>>,
    catalog_loaded: bool,
    work: work::Work,
    pub open: bool,
    setup: bool,
    configuring: bool,
    config: Config,
    editing: usize,
    prompt: Entity<InputState>,
    base: Entity<InputState>,
    models: Entity<InputState>,
    key: Entity<InputState>,
    scope: Scope,
    edit: bool,
    history: Vec<(String, String)>,
    status: String,
    tasks: tasks::Center,
    skills: Option<Vec<PathBuf>>,
    running: Option<Running>,
    change: Option<Change>,
    serial: u64,
    scroll: ScrollHandle,
    auth: Option<async_channel::Sender<()>>,
    connected: Option<bool>,
    fetching: bool,
    balance: String,
    offers: Vec<String>,
}

impl Agent {
    pub(crate) fn prediction_request(
        &self,
        (provider, model, base): &(usize, String, String),
        context: &str,
        extended: bool,
    ) -> Result<
        (
            async_channel::Sender<()>,
            async_channel::Receiver<PredictionEvent>,
        ),
        String,
    > {
        let profile = self
            .config
            .profiles
            .get(*provider)
            .filter(|p| &p.base == base && p.models.contains(model))
            .ok_or("请重新选择补全模型")?;
        let claude = *provider == 2;
        let body = transport::messages(
            model,
            claude,
            &[],
            if extended {
                "在 JSON 的 before 和 after 间续写三种备选。每个候选一行，最多120字，跨段用符号↵代替空行，不要序号、解释或重复原文。"
            } else {
                "在 JSON 的 before 和 after 之间补写一小段。仅输出插入文字，最多30字，单行，不重复左右原文，不加解释。标题和相邻段落仅供参考。"
            },
            context,
            false,
        );
        if *provider == CHATGPT {
            return Ok(codex::start(body));
        }
        transport::start(transport::Request {
            url: transport::endpoint(base, claude)?,
            claude,
            payload: body,
            use_key: profile.key,
        })
    }
    fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let editor = cx.weak_entity();
        cx.intercept_keystrokes(move |e, w, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let Some(a) = editor.read(cx).agent.as_ref() else {
                return;
            };
            if !a.open
                || !a.work.inline
                || a.setup
                || a.work.drawer
                || !matches!(e.keystroke.key.as_str(), "escape" | "enter")
                || e.keystroke.modifiers.shift
            {
                return;
            }
            if !a.prompt.read(cx).focus_handle(cx).is_focused(w)
                && !editor.read(cx).focus.is_focused(w)
            {
                return;
            }
            if e.keystroke.key == "enter"
                && (a.change.is_none() || !a.prompt.read(cx).value().trim().is_empty())
            {
                return;
            }
            if a.prompt
                .clone()
                .update(cx, |v, cx| v.marked_text_range(w, cx).is_some())
            {
                return;
            }
            cx.stop_propagation();
            w.prevent_default();
            editor.update(cx, |s, cx| {
                if e.keystroke.key == "escape" {
                    let a = s.ai();
                    a.stop();
                    a.change = None;
                    a.end_inline();
                    a.status = "已取消改写".into();
                    w.focus(&s.focus);
                } else {
                    s.decide(true, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        let config = Config::read();
        let profile = config.profile();
        let prompt = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .rows(3)
                .soft_wrap(true)
                .placeholder(crate::locale::tr("输入需求，或拖入文本文件和图片…"))
        });
        let base = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(profile.base.clone())
                .placeholder("https://…/v1")
        });
        let models = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(profile.models.join(", "))
                .placeholder(crate::locale::tr("模型 ID，多个用逗号分隔"))
        });
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder(crate::locale::tr("留空保留原地址的密钥"))
        });
        Self {
            open: false,
            return_to: None,
            pinned: None,
            dialogue: vec![],
            knowledge: Default::default(),
            evidence: vec![],
            expanded: None,
            selected: Default::default(),
            review_file: 0,
            plan: None,
            journal: Default::default(),
            attachments: vec![],
            loading_files: None,
            usage: Default::default(),
            reviews: vec![],
            menu: None,
            catalog: None,
            catalog_loaded: false,
            work: work::Work::load(),
            configuring: false,
            setup: profile.models.is_empty(),
            editing: config.provider,
            config,
            prompt,
            base,
            models,
            key,
            scope: Scope::Agent,
            edit: false,
            history: vec![],
            status: String::new(),
            tasks: Default::default(),
            skills: None,
            running: None,
            change: None,
            serial: 0,
            scroll: ScrollHandle::new(),
            auth: None,
            connected: None,
            fetching: false,
            balance: String::new(),
            offers: vec![],
        }
    }
    fn end_inline(&mut self) {
        self.dialogue.clear();
        self.work.pieces.clear();
        self.work.part = 0;
        self.pinned = None;
        self.work.inline = false;
        if let Some((open, scope, edit, prompt)) = self.return_to.take() {
            self.open = open;
            self.scope = scope;
            self.edit = edit;
            self.prompt = prompt;
        }
    }
    fn stop(&mut self) {
        self.loading_files = None;
        self.catalog = None;
        self.auth = None;
        self.fetching = false;
        self.serial += 1;
        if let Some(r) = self.running.take() {
            self.tasks.finish(r.id, "已取消");
            let _ = r.stop.try_send(());
            self.status = "已停止，未修改文档".into();
        }
    }
    pub fn clear(&mut self) {
        self.evidence.clear();
        self.expanded = None;
        self.end_inline();
        self.selected.clear();
        self.plan = None;
        self.reviews.clear();
        self.journal.open = false;
        self.attachments.clear();
        self.usage = Default::default();
        self.menu = None;
        self.work.reset();
        self.stop();
        self.history.clear();
        self.change = None;
        self.status.clear();
        if matches!(self.scope, Scope::Document | Scope::Selection) {
            self.scope = Scope::Agent;
        }
        self.edit = false;
    }
    fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Editor>) {
        self.reset_document(w, cx);
        self.scope = Scope::Agent;
    }
    pub fn reset_document(&mut self, w: &mut Window, cx: &mut Context<Editor>) {
        self.clear();
        self.prompt.update(cx, |v, cx| v.set_value("", w, cx));
    }
    fn can_configure(&self) -> bool {
        self.running.is_none()
            && self.change.is_none()
            && self.plan.is_none()
            && !self.work.inline
            && self.loading_files.is_none()
    }
    fn configure(&mut self, i: usize, w: &mut Window, cx: &mut Context<Editor>) {
        self.stop();
        self.editing = i;
        self.balance.clear();
        self.offers.clear();
        self.configuring = true;
        let p = &self.config.profiles[i];
        self.base
            .update(cx, |v, cx| v.set_value(p.base.clone(), w, cx));
        self.models
            .update(cx, |v, cx| v.set_value(p.models.join(", "), w, cx));
        self.key.update(cx, |v, cx| v.set_value("", w, cx));
        self.status.clear();
        if i == CHATGPT {
            self.authorize(codex::Action::Check, cx);
        }
    }

    fn save_profile(&mut self, w: &mut Window, cx: &mut Context<Editor>) -> Result<(), String> {
        if self.editing == CHATGPT {
            if self.connected != Some(true) {
                return Err("请先登录 ChatGPT".into());
            }
            return self.save_browser(w, cx);
        }
        let base = self.base.read(cx).value().trim().to_string();
        let url = transport::endpoint(&base, self.editing == 2)?;
        let models: Vec<_> = self
            .models
            .read(cx)
            .value()
            .split([',', '，'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if models.is_empty() {
            return Err("请输入服务商提供的模型 ID".into());
        }
        let key = self.key.read(cx).value();
        let before = &self.config.profiles[self.editing];
        let mut keyed = before.key
            && transport::endpoint(&before.base, self.editing == 2)
                .ok()
                .as_ref()
                == Some(&url);
        if !key.trim().is_empty() {
            transport::store_key(url.as_str(), key.trim())?;
            keyed = true;
        }
        let mut config = self.config.clone();
        config.profiles[self.editing] = Profile {
            base,
            models,
            key: keyed,
        };
        config.use_provider(self.editing);
        config.model = 0;
        config.save()?;
        self.key.update(cx, |v, cx| v.set_value("", w, cx));
        self.switch(config);
        Ok(())
    }
    fn switch(&mut self, config: Config) {
        self.evidence.clear();
        self.catalog_loaded = false;
        self.menu = None;
        self.work.reset();
        self.stop();
        self.history.clear();
        self.change = None;
        self.status.clear();
        self.setup = false;
        self.config = config;
    }
    fn select_model(&mut self, provider: usize, name: &str) -> Result<(), String> {
        let mut config = self.config.clone();
        config.model = config.profiles[provider]
            .models
            .iter()
            .position(|m| m == name)
            .ok_or("模型列表已更新，请重新选择")?;
        let changed = config.provider != provider;
        config.use_provider(provider);
        config.save()?;
        self.config = config;
        self.menu = None;
        self.status = if changed && !self.history.is_empty() && !self.edit {
            format!("下次发送将向 {} 附带最近 6 轮对话", SERVICES[provider].0)
        } else {
            String::new()
        };
        Ok(())
    }
    fn finish(&mut self, result: Result<(), String>) {
        let Some(r) = self.running.take() else { return };
        if result.is_err() || r.reply.trim().is_empty() {
            self.tasks.finish(r.id, "请求失败");
        }
        if let Err(e) = result {
            self.status = e;
            return;
        }
        if r.reply.trim().is_empty() {
            self.status = "未收到文本，请检查模型是否支持对话".into();
            return;
        }
        if let Some(sources) = r.sources {
            match sources.plan(&r.reply) {
                Ok((summary, plan)) => {
                    self.review_plan(plan);
                    self.tasks.finish(
                        r.id,
                        if self.plan.is_some() {
                            "已生成方案"
                        } else {
                            "无文件变更"
                        },
                    );
                    self.history.push((r.question, summary));
                    self.status = if self.plan.is_some() {
                        "待确认 · 尚未写入"
                    } else {
                        "没有文件变更"
                    }
                    .into();
                }
                Err(e) => {
                    self.tasks.finish(r.id, "方案无效");
                    self.history.push((r.question, e.clone()));
                    self.status = e;
                }
            }
        } else if let Some(target) = r.target {
            if target.text[target.range.clone()].replace("\r\n", "\n")
                == r.reply.replace("\r\n", "\n")
            {
                self.status = "原文无需修改".into();
            } else {
                self.work
                    .review(&target.text[target.range.clone()], &r.reply);
                self.change = Some(Change {
                    target,
                    #[cfg(feature = "layout-test")]
                    reply: r.reply,
                });
            }
        } else if self.work.inline {
            self.dialogue.push((r.question, r.reply));
            if self.dialogue.len() > 6 {
                self.dialogue.remove(0);
            }
            self.status.clear();
        } else {
            self.history.push((r.question, r.reply));
            if let Err(e) = self.work.record(&self.history, &self.config) {
                self.status = e;
            }
        }
    }
}
impl Editor {
    pub(crate) fn show_ai_sidebar(&self) -> bool {
        self.agent
            .as_ref()
            .is_some_and(|a| a.open && !a.work.inline)
    }
    pub(crate) fn hide_chat(&mut self) {
        if let Some(a) = self.agent.as_mut().filter(|a| !a.work.inline) {
            a.open = false;
        }
    }
    pub(super) fn ai_open(&self) -> bool {
        self.agent.as_ref().is_some_and(|a| a.open)
    }
    fn ai(&mut self) -> &mut Agent {
        self.agent.as_mut().unwrap()
    }
    #[cfg(feature = "layout-test")]
    pub(crate) fn mock_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.restore_doc("原句".into(), 0, w, cx);
        self.span = Some((0, 6));
        self.toggle_ai(true, true, w, cx);
        let buffer = self.buffer_id.clone();
        let a = self.ai();
        a.setup = false;
        a.work.inline = true;
        a.work.review("原句", "新句");
        a.change = Some(Change {
            target: Target {
                buffer,
                text: "原句".into(),
                range: 0..6,
            },
            reply: "新句".into(),
        });
        a.prompt.update(cx, |v, cx| {
            v.set_value("", w, cx);
            v.focus(w, cx);
        });
        cx.notify();
    }
    pub(super) fn toggle_ai(
        &mut self,
        selection: bool,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending {
            return;
        }
        self.tools.writing.focus = false;
        if self.agent.as_ref().is_some_and(|a| a.work.inline) {
            let a = self.ai();
            if selection {
                a.prompt.update(cx, |v, cx| v.focus(w, cx));
                return;
            }
            a.stop();
            a.change = None;
            a.end_inline();
            w.focus(&self.focus);
            cx.notify();
            return;
        }
        if self.ai_open() && !selection {
            let a = self.ai();
            a.open = false;
            if !a.configuring || a.running.is_some() {
                a.stop();
            }
            w.focus(&self.focus);
            cx.notify();
            return;
        }
        if selection && self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        if selection
            && edit
            && self.selection_range().is_some_and(|r| r.is_empty())
            && let Some(l) = self
                .live
                .as_mut()
                .filter(|l| l.marked.is_none() && !l.text().trim().is_empty())
        {
            l.select(0..l.text().len());
        }
        let range = self.selection_range().filter(|r| {
            !r.is_empty()
                || (selection
                    && edit
                    && self
                        .live
                        .as_ref()
                        .is_some_and(|l| l.part.is_none() && l.text().trim().is_empty()))
        });
        let selected = range.is_some();
        let pinned = if selection && edit {
            range.map(|range| Target {
                buffer: self.buffer_id.clone(),
                text: self.snapshot(cx),
                range,
            })
        } else {
            None
        };
        let a = self.agent.get_or_insert_with(|| Agent::new(w, cx));
        if selection && (a.running.is_some() || a.plan.is_some() || a.change.is_some()) {
            a.status = "请先完成当前建议".into();
            cx.notify();
            return;
        }
        if pinned.is_some() && !a.setup {
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .rows(2)
                    .soft_wrap(true)
                    .placeholder(crate::locale::tr("输入问题或修改要求…"))
            });
            a.return_to = Some((
                a.open,
                a.scope,
                a.edit,
                std::mem::replace(&mut a.prompt, input),
            ));
            a.pinned = pinned;
        }
        self.tools.outline = false;
        self.nav.links_open = false;
        a.open = true;
        a.menu = None;
        if selection && a.running.is_none() && a.plan.is_none() {
            a.work.drawer = false;
            a.work.inline = edit && selected && !a.setup;
            a.scope = Scope::Selection;
            a.edit = edit;
            a.status = if selected {
                String::new()
            } else {
                "请在正文中选中文字".into()
            };
        }
        if !a.setup {
            a.prompt.update(cx, |v, cx| v.focus(w, cx));
        }
        cx.notify();
    }
    fn prompt_box(a: &Agent, height: Pixels, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .flex_shrink_0()
            .capture_action(
                cx.listener(|s, action: &gpui_component::input::Enter, w, cx| {
                    if action.secondary || w.modifiers().shift {
                        return;
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                    s.submit_prompt(w, cx);
                }),
            )
            .child(Input::new(&a.prompt).w_full().h(height))
    }
    fn submit_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ai().work.inline && self.ai().change.is_some() {
            let a = self.ai();
            if a.prompt
                .update(cx, |v, cx| v.marked_text_range(w, cx).is_some())
            {
                return;
            }
            let instruction = a.prompt.read(cx).value().trim().to_owned();
            if instruction.is_empty() {
                self.decide(true, w, cx);
                return;
            }
            let change = self.ai().change.take().unwrap();
            if !self.buffer_id.same(&change.target.buffer)
                || self.snapshot(cx) != change.target.text
                || (!self.ai().work.inline
                    && self.selection_range() != Some(change.target.range.clone()))
            {
                self.ai().change = Some(change);
                self.ai().status = "原文或选区已变化，请重新选择".into();
                cx.notify();
                return;
            }
            let prompt = format!(
                "在上次改写稿的基础上继续修改，只输出完整的新稿。\n上次稿件：\n{}\n新要求：{}",
                diff::compose(&self.ai().work.pieces),
                instruction
            );
            self.ai()
                .prompt
                .update(cx, |v, cx| v.set_value(prompt, w, cx));
            if let Err(error) = self.send_ai(cx) {
                self.ai().change = Some(change);
                self.ai().status = error;
                self.ai()
                    .prompt
                    .update(cx, |v, cx| v.set_value(instruction, w, cx));
            } else {
                self.ai().prompt.update(cx, |v, cx| v.set_value("", w, cx));
            }
            cx.notify();
            return;
        }
        let a = self.ai();
        if a.running.is_some()
            || a.plan.is_some()
            || a.change.is_some()
            || a.setup
            || a.prompt
                .update(cx, |v, cx| v.marked_text_range(w, cx).is_some())
        {
            return;
        }
        a.menu = None;
        if let Err(e) = self.send_ai(cx) {
            self.ai().status = e;
        } else if !self.ai().edit || self.ai().work.inline {
            self.ai().prompt.update(cx, |v, cx| v.set_value("", w, cx));
        }
        cx.notify();
    }
    pub(super) fn explain_excerpt(
        &mut self,
        title: String,
        text: String,
        study: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.len() > 65536 {
            self.message = "PDF 选区超过 64 KiB，请缩小范围".into();
            return;
        }
        if self.agent.as_ref().is_some_and(|a| {
            a.work.inline
                || a.running.is_some()
                || a.change.is_some()
                || a.plan.is_some()
                || !a.attachments.is_empty()
                || a.loading_files.is_some()
                || !a.prompt.read(cx).value().is_empty()
        }) {
            self.message = "请先处理 AI 面板中的内容".into();
            cx.notify();
            return;
        }
        let mut files = vec![attachments::Attachment::reference(title, text)];
        if study {
            let note = self.snapshot(cx);
            if note.trim().is_empty() || note.len() > 128 * 1024 {
                self.message = "精读需要非空且不超过 128 KiB 的笔记；只读选区请用 AI 解释".into();
                return;
            }
            files.push(attachments::Attachment::reference(
                "当前笔记全文（含未保存修改）".into(),
                note,
            ));
        }
        let a = self.agent.get_or_insert_with(|| Agent::new(w, cx));
        a.menu = None;
        self.tools.outline = false;
        self.nav.links_open = false;
        a.attachments = files;
        a.status = "请核对附件后发送，可移除笔记".into();
        a.open = true;
        a.scope = Scope::None;
        a.edit = false;
        a.work.inline = false;
        a.work.drawer = false;
        a.prompt.update(cx, |v, cx| {
            v.set_value(
                if study {"请结合附件中的 PDF 选区与笔记精读论文。按公式与变量、方法与假设、实验与结论分别解释，引用文件名和页码，区分论文原文、笔记观点与推断；缺失的信息请注明。"}else{"请用中文解释 PDF 选区，说明关键概念和推理过程，标明文件名与页码。"},
                w,
                cx,
            );
            v.focus(w, cx);
        });
        cx.notify();
    }
}
