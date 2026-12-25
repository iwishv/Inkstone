use super::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;
mod accounts;
pub(crate) mod batch;
mod codex;
mod context;
mod folder;
#[cfg(feature = "layout-test")]
mod test_window;
mod transport;
mod ui;
pub(crate) mod work;
#[cfg(feature = "layout-test")]
pub(super) use test_window::smoke;

const CHATGPT: usize = 7;
pub(crate) use transport::Event as PredictionEvent;
const SERVICES: [(&str, &str); 8] = [
    ("Nexus", "https://nexusapi.dpdns.org/v1"),
    ("OpenAI API", "https://api.openai.com/v1"),
    ("Claude", "https://api.anthropic.com/v1"),
    (
        "Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
    ),
    ("DeepSeek", "https://api.deepseek.com/v1"),
    ("Ollama", "http://localhost:11434/v1"),
    ("自定义", ""),
    ("OpenAI", "ChatGPT · Codex"),
];
#[derive(Serialize, Deserialize, Clone, Default)]
struct Profile {
    base: String,
    models: Vec<String>,
    key: bool,
}
#[derive(Serialize, Deserialize, Clone)]
struct Config {
    profiles: Vec<Profile>,
    provider: usize,
    model: usize,
    // Preserve previously saved custom prompts without using them in chat.
    #[serde(rename = "commands", skip_serializing_if = "Option::is_none")]
    legacy_commands: Option<[String; 4]>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: SERVICES
                .iter()
                .map(|(_, url)| Profile {
                    base: url.to_string(),
                    ..Default::default()
                })
                .collect(),
            provider: 0,
            model: 0,
            legacy_commands: None,
        }
    }
}
impl Config {
    fn file() -> Option<PathBuf> {
        if cfg!(feature = "layout-test") {
            return None;
        }
        Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/Inkstone/ai.json"),
        )
    }
    fn read() -> Self {
        Self::file()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|data| serde_json::from_slice::<Self>(&data).ok())
            .map(|mut c| {
                if c.profiles.len() == CHATGPT {
                    c.profiles.push(Self::default().profiles[CHATGPT].clone());
                }
                c
            })
            .filter(|c| c.profiles.len() == SERVICES.len() && c.provider < SERVICES.len())
            .unwrap_or_default()
    }
    fn save(&self) -> Result<(), String> {
        if let Some(file) = Self::file() {
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|_| "不能创建配置目录")?;
            document::save(&file, &serde_json::to_string_pretty(self).unwrap())
                .map_err(|_| "保存 AI 配置失败")?;
        }
        Ok(())
    }
    fn profile(&self) -> &Profile {
        &self.profiles[self.provider]
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Agent,
    Folder,
    None,
    Selection,
    Document,
}
struct Target {
    text: String,
    range: Range<usize>,
}
struct Change {
    target: Target,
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
    plan: Option<batch::Batch>,
    undo_batch: Option<batch::Batch>,
    menu: Option<ChatMenu>,
    catalog: Option<Task<()>>,
    catalog_loaded: bool,
    work: work::Work,
    pub open: bool,
    setup: bool,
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
    running: Option<Running>,
    change: Option<Change>,
    serial: u64,
    scroll: ScrollHandle,
    auth: Option<async_channel::Sender<()>>,
    connected: bool,
    fetching: bool,
    balance: String,
    offers: Vec<String>,
}

impl Agent {
    pub(crate) fn prediction_request(
        &self,
        (provider, model, base): &(usize, String, String),
        context: &str,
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
            "在 JSON 的 before 和 after 之间补写一小段。仅输出插入文字，最多30字，单行，不重复左右原文，不加解释。标题和相邻段落仅供参考。",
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
                    a.work.inline = false;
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
                .placeholder("输入你的需求…")
        });
        let base = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(profile.base.clone())
                .placeholder("https://…/v1")
        });
        let models = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(profile.models.join(", "))
                .placeholder("模型 ID，多个用逗号分隔")
        });
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("留空保留原地址的密钥")
        });
        Self {
            open: false,
            plan: None,
            undo_batch: None,
            menu: None,
            catalog: None,
            catalog_loaded: false,
            work: work::Work::load(),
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
            running: None,
            change: None,
            serial: 0,
            scroll: ScrollHandle::new(),
            auth: None,
            connected: false,
            fetching: false,
            balance: String::new(),
            offers: vec![],
        }
    }
    fn stop(&mut self) {
        self.catalog = None;
        self.auth = None;
        self.fetching = false;
        self.serial += 1;
        if let Some(r) = self.running.take() {
            let _ = r.stop.try_send(());
            self.status = "已停止，未修改文档".into();
        }
    }
    pub fn clear(&mut self) {
        self.plan = None;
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
    fn configure(&mut self, i: usize, w: &mut Window, cx: &mut Context<Editor>) {
        self.stop();
        self.editing = i;
        self.balance.clear();
        self.offers.clear();
        self.setup = true;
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
            if !self.connected {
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
        config.provider = self.editing;
        config.model = 0;
        config.save()?;
        self.key.update(cx, |v, cx| v.set_value("", w, cx));
        self.switch(config);
        Ok(())
    }
    fn switch(&mut self, config: Config) {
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
        config.provider = provider;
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
                    self.plan = plan;
                    self.history.push((r.question, summary));
                    self.status = if self.plan.is_some() {
                        "待确认 · 尚未写入"
                    } else {
                        "没有文件变更"
                    }
                    .into();
                }
                Err(e) => {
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
                    reply: r.reply,
                });
            }
        } else {
            self.history.push((r.question, r.reply));
            if let Err(e) = self.work.record(&self.history, &self.config) {
                self.status = e;
            }
        }
    }
}
impl Editor {
    pub(super) fn ai_open(&self) -> bool {
        self.agent.as_ref().is_some_and(|a| a.open)
    }
    pub(crate) fn inline_review(&self, cx: &mut Context<Self>) -> Option<Div> {
        let a = self.agent.as_ref()?;
        if !a.open || a.setup || a.work.drawer || self.settings.open {
            return None;
        }
        if !a.work.inline && a.change.is_none() {
            return None;
        }
        let b = self.sheet.bounds();
        let width = (b.size.width - px(20.)).min(px(540.)).max(px(210.));
        let y = self
            .tools
            .anchor
            .map(|p| p.y + px(38.))
            .unwrap_or(b.top() + px(12.))
            .min(b.bottom() - px(230.))
            .max(b.top());
        let mut panel = div()
            .absolute()
            .left(b.left() + px(10.))
            .top(y)
            .w(width)
            .p_3()
            .rounded_lg()
            .shadow_md()
            .bg(ink::paper())
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm();
        if a.running.is_some() {
            return Some(
                panel
                    .child("改写中 · Esc 取消")
                    .child(Input::new(&a.prompt).h(px(42.))),
            );
        }
        if a.change.is_some() {
            let i = a.work.part;
            let (old, new) = a.work.pieces.get(i)?;
            panel = panel
                .child(
                    div()
                        .id("rewrite-diff")
                        .max_h(px(130.))
                        .overflow_y_scroll()
                        .child(div().text_color(ink::danger()).child(format!("− {old}")))
                        .child(div().text_color(ink::accent()).child(format!("+ {new}"))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .child(format!("{}/{}", i + 1, a.work.pieces.len()))
                        .child(
                            button("保留原段")
                                .on_click(cx.listener(|s, _, w, cx| s.decide(false, w, cx))),
                        )
                        .child(
                            button("采用此段")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, w, cx| s.decide(true, w, cx))),
                        ),
                );
            if a.work.inline {
                panel = panel
                    .child("回车采用此段 · Esc 取消 · 输入新要求继续修改")
                    .child(Self::prompt_box(a, px(55.), cx))
                    .child(button("继续调整").on_click(cx.listener(|s, _, w, cx| {
                        if s.ai().prompt.read(cx).value().trim().is_empty() {
                            s.ai().prompt.update(cx, |v, cx| v.focus(w, cx));
                        } else {
                            s.submit_prompt(w, cx);
                        }
                    })));
            }
        } else {
            panel = panel
                .child("改写选区 · 输入要求")
                .child(Self::prompt_box(a, px(72.), cx))
                .child(
                    div()
                        .flex()
                        .child(button("取消").on_click(cx.listener(|s, _, w, cx| {
                            s.ai().work.inline = false;
                            w.focus(&s.focus);
                            cx.notify();
                        })))
                        .child(
                            button("生成建议")
                                .bg(ink::active())
                                .on_click(cx.listener(|s, _, w, cx| s.submit_prompt(w, cx))),
                        ),
                );
        }
        Some(panel)
    }
    fn ai(&mut self) -> &mut Agent {
        self.agent.as_mut().unwrap()
    }
    #[cfg(feature = "layout-test")]
    pub(crate) fn mock_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.restore_doc("原句".into(), 0, w, cx);
        self.span = Some((0, 6));
        self.toggle_ai(true, true, w, cx);
        let a = self.ai();
        a.setup = false;
        a.work.inline = true;
        a.work.review("原句", "新句");
        a.change = Some(Change {
            target: Target {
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
        if self.ai_open() && !selection {
            let a = self.ai();
            a.work.inline = false;
            a.open = false;
            a.stop();
            a.key.update(cx, |v, cx| v.set_value("", w, cx));
            w.focus(&self.focus);
            cx.notify();
            return;
        }
        if self.settings.open {
            self.toggle_settings(w, cx);
        }
        let selected = self.selection_range().is_some_and(|r| !r.is_empty());
        let a = self.agent.get_or_insert_with(|| Agent::new(w, cx));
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
            if self.snapshot(cx) != change.target.text
                || self.selection_range() != Some(change.target.range.clone())
            {
                self.ai().change = Some(change);
                self.ai().status = "原文或选区已变化，请重新选择".into();
                cx.notify();
                return;
            }
            let prompt = format!(
                "在上次改写稿的基础上继续修改，只输出完整的新稿。\n上次稿件：\n{}\n新要求：{}",
                change.reply, instruction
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
    fn send_ai(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let a = self.agent.as_ref().unwrap();
        if a.running.is_some() || a.change.is_some() || a.plan.is_some() || a.setup {
            return Ok(());
        }
        let question = a.prompt.read(cx).value().trim().to_string();
        if question.is_empty() {
            return Err("请输入你的需求".into());
        }
        let agent = a.scope == Scope::Agent;
        if agent && self.tree.is_none() {
            return Err("请先打开笔记目录".into());
        }
        if agent && let Some(plan) = self.title_plan(&question, cx)? {
            let a = self.ai();
            a.history
                .push((question, "已定位当前笔记的标题，请检查预览。".into()));
            a.plan = Some(plan);
            a.status = "仅修改标题 · 待确认".into();
            a.scroll.scroll_to_bottom();
            return Ok(());
        }
        let target = if matches!(a.scope, Scope::None | Scope::Folder | Scope::Agent) {
            if a.edit {
                return Err("改写需要选区或全文".into());
            }
            None
        } else {
            let text = self.snapshot(cx);
            let range = if a.scope == Scope::Selection {
                self.selection_range()
                    .filter(|r| !r.is_empty() && text.get(r.clone()).is_some())
                    .ok_or("请在即时编辑区选中文字")?
            } else {
                0..text.len()
            };
            Some(Target { text, range })
        };
        let context = target.as_ref().map_or("", |t| &t.text[t.range.clone()]);
        let refs = if a.work.inline {
            String::new()
        } else {
            work::references(self.tree.as_ref().map(|t| t.root.as_path()), &question)?
        };
        if question.len() + context.len() + refs.len() > 512 * 1024 {
            return Err("输入超过 512 KB，请缩小选区".into());
        }
        let profile = a.config.profile();
        let model = profile.models.get(a.config.model).ok_or("请配置模型")?;
        let claude = a.config.provider == 2;
        if !profile.key && a.config.provider < 5 {
            return Err("请先在配置中填写 API Key".into());
        }
        let tool = if agent {
            batch::GUIDE
        } else if !a.edit && question.starts_with("/工具 ") {
            r#"只提议一个操作并输出纯 JSON：{"tool":"search","name":"关键词"} 或 {"tool":"read","name":"相对路径.md"} 或 {"tool":"write","name":"相对路径.md","content":"完整文件内容"}。不要说操作已执行。"#
        } else {
            ""
        };
        let mut payload = transport::messages(
            model,
            claude,
            &a.history,
            &format!("{tool}{question}{refs}"),
            context,
            a.edit,
        );
        let endpoint = (a.config.provider != CHATGPT)
            .then(|| transport::endpoint(&profile.base, claude))
            .transpose()?;
        let use_key = profile.key;
        let root = self
            .tree
            .as_ref()
            .filter(|_| agent || a.scope == Scope::Folder)
            .map(|t| t.root.clone());
        let (stop, cancel) = async_channel::bounded(1);
        let scan = root.as_ref().map(|dir| {
            let dir = dir.clone();
            let query = match a.history.last() {
                Some((previous, _)) => format!("{question}\n{previous}"),
                None => question.clone(),
            };
            let budget = 524288 - question.len() - refs.len();
            let current = self
                .path
                .as_ref()
                .filter(|p| p.starts_with(&dir))
                .map(|p| (p.clone(), self.snapshot(cx)));
            cx.background_executor().spawn(async move {
                let mut sources = agent.then(|| batch::Sources {
                    root: dir.clone(),
                    ..Default::default()
                });
                let extra = folder::scan(&dir, &query, current, budget, cancel, sources.as_mut());
                (extra, sources)
            })
        });
        let a = self.ai();
        a.serial += 1;
        let id = a.serial;
        a.status.clear();
        a.running = Some(Running {
            sources: None,
            id,
            stop,
            question,
            target: if a.edit { target } else { None },
            reply: String::new(),
        });
        cx.spawn(async move |editor, cx| {
            let mut sources = None;
            if let Some(scan) = scan {
                let (extra, scanned) = scan.await;
                sources = scanned;
                if let Some(last) = payload["messages"]
                    .as_array_mut()
                    .and_then(|m| m.last_mut())
                    && let Some(serde_json::Value::String(q)) = last.get_mut("content")
                {
                    if let Some(src) = &sources {
                        q.insert_str(0, &src.focus_hint());
                    }
                    q.push_str(&extra);
                }
            }
            for round in 0..=3 {
                let Ok(Some(rx)) = editor.update(cx, |s, cx| {
                    let changed = root.is_some() && s.tree.as_ref().map(|t| &t.root) != root.as_ref();
                    let a = s.agent.as_mut()?;
                    let running = a.running.as_mut().filter(|r| r.id == id)?;
                    running.sources = sources.take();
                    let result = if let Some(error) = running.sources.as_mut().and_then(|src|src.error.take()) {
                        Err(error)
                    } else if changed {
                        Err("目录已切换，请重新提问".into())
                    } else if let Some(url) = endpoint.clone() {
                        transport::start(transport::Request {
                            url,
                            claude,
                            payload: payload.clone(),
                            use_key,
                        })
                    } else {
                        Ok(codex::start(payload.clone()))
                    };
                    match result {
                        Ok((stop, rx)) => {
                            running.stop = stop;
                            Some(rx)
                        }
                        Err(e) => {
                            a.finish(Err(e));
                            cx.notify();
                            None
                        }
                    }
                }) else {
                    return;
                };
                loop {
                    let first = rx
                        .recv()
                        .await
                        .unwrap_or_else(|_| transport::Event::End(Err("模型连接意外关闭".into())));
                    let mut incoming = String::new();
                    let mut replace = false;
                    let mut end = None;
                    for e in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())) {
                        match e {
                            transport::Event::Text(t) => incoming.push_str(&t),
                            transport::Event::Final(t) => {
                                replace = true;
                                incoming = t;
                            }
                            transport::Event::End(result) => {
                                end = Some(result);
                                break;
                            }
                        }
                    }
                    let finished = end.is_some();
                    let mut retry = None;
                    if editor
                        .update(cx, |s, cx| {
                            let Some(a) = s.agent.as_mut() else {
                                return false;
                            };
                            let Some(r) = a.running.as_mut().filter(|r| r.id == id) else {
                                return false;
                            };
                            if replace {
                                r.reply.clear();
                            }
                            r.reply.push_str(&incoming);
                            if matches!(&end,Some(Ok(()))) && r.sources.is_some()
                                && let Some(names)=context::requested(&r.reply) {
                                if round < 3 {
                                    a.status = format!("正在补读 {} 篇笔记…",names.len());
                                    retry = Some((r.sources.take().unwrap(),names));
                                    r.reply.clear();
                                    cx.notify();
                                    return true;
                                }
                                end = Some(Err("已补读三轮，请缩小本次任务范围".into()));
                            }
                            if let Some(result) = end {
                                a.status.clear();
                                a.finish(result);
                            }
                            a.scroll.scroll_to_bottom();
                            cx.notify();
                            true
                        })
                        .ok()
                        != Some(true) {return;}
                    if let Some((mut src,names))=retry {
                        let (updated,more)=cx.background_executor().spawn(async move {
                            let more=src.supplement(names);
                            (src,more)
                        }).await;
                        let mut updated=updated;
                        match more {
                            Ok(extra)=>{
                                if let Some(serde_json::Value::String(q))=payload["messages"].as_array_mut()
                                    .and_then(|m|m.last_mut()).and_then(|v|v.get_mut("content")){
                                    q.push_str("\n墨页已自动补读。请继续处理原需求，不要重复请求已提供的正文。");
                                    q.push_str(&extra);
                                }
                            }
                            Err(e)=>updated.error=Some(e),
                        }
                        sources = Some(updated);
                        break;
                    }
                    if finished {return;}
                    cx.background_executor()
                        .timer(Duration::from_millis(40))
                        .await;
                }
            }
        })
        .detach();
        Ok(())
    }
    fn accept_ai(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(change) = self.ai().change.take() else {
            return;
        };
        if self.snapshot(cx) != change.target.text
            || self.pending
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            self.ai().status = "原文已变更或正在输入，未覆盖。请重试。".into();
            self.ai().change = Some(change);
            return;
        }
        let replacement = change
            .reply
            .replace("\r\n", "\n")
            .replace('\n', self.newline);
        self.splice_doc(change.target.range, &replacement, w, cx);
        self.ai().work.inline = false;
        self.ai().status = "已应用 · ⌘Z 可撤销".into();
    }
    pub(super) fn explain_excerpt(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.agent.as_ref().is_some_and(|a| {
            a.running.is_some()
                || a.change.is_some()
                || a.plan.is_some()
                || !a.prompt.read(cx).value().is_empty()
        }) {
            self.message = "请先处理 AI 面板中的内容".into();
            cx.notify();
            return;
        }
        let a = self.agent.get_or_insert_with(|| Agent::new(w, cx));
        a.open = true;
        a.scope = Scope::None;
        a.edit = false;
        a.work.inline = false;
        a.work.drawer = false;
        a.prompt.update(cx, |v, cx| {
            v.set_value(
                format!("请用中文解释这段论文，说明关键概念和推理过程：\n{text}"),
                w,
                cx,
            );
            v.focus(w, cx);
        });
        cx.notify();
    }
}
