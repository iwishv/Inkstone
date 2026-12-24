use super::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;
mod accounts;
mod codex;
#[cfg(feature = "layout-test")]
mod test_window;
mod transport;
mod ui;
mod work;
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
const LABELS: [&str; 4] = ["润色", "翻译", "总结", "扩写"];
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
    commands: [String; 4],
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
            commands: [
                "润色以下文字，保留原意、Markdown 格式和公式。",
                "请翻译为简体中文，保留专业术语、格式和公式。",
                "请归纳要点、结论和局限。",
                "请扩展以下内容，不要虚构数据或出处。",
            ]
            .map(String::from),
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
    commands: [Entity<InputState>; 4],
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
        let config = Config::read();
        let profile = config.profile();
        let prompt = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .rows(3)
                .soft_wrap(true)
                .placeholder("Enter 发送 · Shift+Enter 换行")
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
        let commands = config.commands.clone().map(|v| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .rows(3)
                    .soft_wrap(true)
                    .placeholder("输入自定义提示词…")
                    .default_value(v)
            })
        });
        Self {
            open: false,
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
            commands,
            scope: Scope::None,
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
        self.menu = None;
        self.work.reset();
        self.stop();
        self.history.clear();
        self.change = None;
        self.status.clear();
        self.scope = Scope::None;
        self.edit = false;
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
        config.commands = std::array::from_fn(|i| self.commands[i].read(cx).value().to_string());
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
        if let Some(target) = r.target {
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
        if !a.open || a.setup || a.work.drawer || a.running.is_some() || self.settings.open {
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
        if selection && a.running.is_none() {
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
        let a = self.ai();
        if a.running.is_some()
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
        } else if !self.ai().edit {
            self.ai().prompt.update(cx, |v, cx| v.set_value("", w, cx));
        }
        cx.notify();
    }
    fn send_ai(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let a = self.agent.as_ref().unwrap();
        if a.running.is_some() || a.change.is_some() || a.setup {
            return Ok(());
        }
        let question = a.prompt.read(cx).value().trim().to_string();
        if question.is_empty() {
            return Err("请输入问题或选择快捷指令".into());
        }
        let target = if a.scope == Scope::None {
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
        let refs = work::references(self.tree.as_ref().map(|t| t.root.as_path()), &question)?;
        if question.len() + context.len() + refs.len() > 512 * 1024 {
            return Err("输入超过 512 KB，请缩小选区".into());
        }
        let profile = a.config.profile();
        let model = profile.models.get(a.config.model).ok_or("请配置模型")?;
        let claude = a.config.provider == 2;
        if !profile.key && a.config.provider < 5 {
            return Err("请先在配置中填写 API Key".into());
        }
        let tool = if !a.edit && question.starts_with("/工具 ") {
            r#"只提议一个操作并输出纯 JSON：{"tool":"search","name":"关键词"} 或 {"tool":"read","name":"相对路径.md"} 或 {"tool":"write","name":"相对路径.md","content":"完整文件内容"}。不要说操作已执行。"#
        } else {
            ""
        };
        let payload = transport::messages(
            model,
            claude,
            &a.history,
            &format!("{tool}{question}{refs}"),
            context,
            a.edit,
        );
        let (stop, rx) = if a.config.provider == CHATGPT {
            codex::start(payload)
        } else {
            transport::start(transport::Request {
                url: transport::endpoint(&profile.base, claude)?,
                claude,
                payload,
                use_key: profile.key,
            })?
        };
        let a = self.ai();
        a.serial += 1;
        let id = a.serial;
        a.status.clear();
        a.running = Some(Running {
            id,
            stop,
            question,
            target: if a.edit { target } else { None },
            reply: String::new(),
        });
        cx.spawn(async move |editor, cx| {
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
                        if let Some(result) = end {
                            a.finish(result);
                        }
                        a.scroll.scroll_to_bottom();
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                    || finished
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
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
}
