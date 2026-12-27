use super::transport::Event;
use async_channel::{Receiver, Sender};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const LOST: &str = "Codex 连接中断，请检查客户端版本和网络";
const LOGIN: &str = "请进入配置 → OpenAI，用 ChatGPT 登录";
pub(super) enum AuthEvent {
    Browser(String),
    Done(Result<bool, String>),
}
#[derive(Clone, Copy)]
pub(super) enum Action {
    Check,
    Login,
    Logout,
}
struct Server {
    child: Child,
    events: mpsc::Receiver<Value>,
    stop: Receiver<()>,
    deadline: Instant,
    _work: tempfile::TempDir,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[cfg(target_os = "linux")]
fn binary() -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let executable = |p: &PathBuf| {
        p.is_absolute()
            && p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if let Some(path) = std::env::var_os("INKSTONE_CODEX") {
        return Some(PathBuf::from(path))
            .filter(executable)
            .ok_or_else(|| "INKSTONE_CODEX 需指向可执行的 Codex CLI 绝对路径".into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    [
        "/usr/bin/codex",
        "/usr/local/bin/codex",
        "/usr/lib/chatgpt/resources/codex",
    ]
    .into_iter()
    .map(PathBuf::from)
    .chain(std::env::split_paths(&path).map(|dir| dir.join("codex")))
    .chain(std::env::home_dir().into_iter().flat_map(|home| {
        [
            ".local/bin/codex",
            ".local/npm-global/bin/codex",
            ".npm-global/bin/codex",
        ]
        .map(|name| home.join(name))
    }))
    .find(executable)
    .ok_or_else(|| "未找到 Codex CLI，请安装后重试，或设置 INKSTONE_CODEX 绝对路径".into())
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn binary() -> Result<PathBuf, String> {
    Err("此平台暂不支持 ChatGPT 授权，请使用 API 模式".into())
}
#[cfg(target_os = "macos")]
fn binary() -> Result<PathBuf, String> {
    [
        "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
        "/Applications/Codex.app/Contents/Resources/codex",
        "/opt/homebrew/bin/codex",
        "/usr/local/bin/codex",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .ok_or_else(|| "未找到 Codex，请安装 ChatGPT 桌面版或 Codex CLI".into())
}

pub(super) fn turn_input(body: &Value) -> Result<Value, String> {
    let messages = body["messages"]
        .as_array()
        .and_then(|m| m.get(1..))
        .filter(|m| !m.is_empty())
        .ok_or(LOST)?;
    let text = if messages.len() == 1 {
        messages[0]["content"].as_str().ok_or(LOST)?.to_owned()
    } else {
        format!(
            "以下是对话记录，请回答最后一条用户消息：\n{}",
            json!(messages)
        )
    };
    let mut input = vec![json!({"type":"text","text":text})];
    if let Some(url) = body.get("formulaImage") {
        input.push(json!({"type":"image","url":url}));
    }
    if let Some(images) = body["chatImages"].as_array() {
        for url in images {
            input.push(json!({"type":"image","url":url}));
        }
    }
    Ok(Value::Array(input))
}

impl Server {
    fn new(stop: Receiver<()>, home: PathBuf) -> Result<Self, String> {
        crate::platform::private_dir(&home).map_err(|_| "无法创建墨页授权目录")?;
        let work = tempfile::tempdir().map_err(|_| "无法创建临时目录")?;
        let mut child = Command::new(binary()?)
            .args([
                "app-server",
                "-c",
                r#"forced_login_method="chatgpt""#,
                "-c",
                "features.shell_tool=false",
                "-c",
                "features.apps=false",
                "-c",
                "features.plugins=false",
                "-c",
                "features.multi_agent=false",
                "-c",
                "web_search=\"disabled\"",
            ])
            .current_dir(work.path())
            .env("CODEX_HOME", &home)
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .env_remove("OPENAI_BASE_URL")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "无法启动 Codex")?;
        let stdout = child.stdout.take().unwrap();
        let (tx, events) = mpsc::sync_channel(128);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line)
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        let mut s = Self {
            child,
            events,
            stop,
            deadline: Instant::now() + Duration::from_secs(300),
            _work: work,
        };
        s.call(0,"initialize",json!({"clientInfo":{"name":"inkstone","title":"墨页","version":env!("CARGO_PKG_VERSION")}}))?;
        s.write(json!({"method":"initialized","params":{}}))?;
        Ok(s)
    }
    fn write(&mut self, v: Value) -> Result<(), String> {
        let input = self.child.stdin.as_mut().ok_or(LOST)?;
        writeln!(input, "{v}")
            .and_then(|_| input.flush())
            .map_err(|_| LOST.into())
    }
    fn next(&mut self) -> Result<Value, String> {
        loop {
            if self.stop.is_closed() || self.stop.try_recv().is_ok() {
                return Err("已取消".into());
            }
            if Instant::now() >= self.deadline {
                return Err("Codex 等待超时，请重试".into());
            }
            match self.events.recv_timeout(Duration::from_millis(100)) {
                Ok(v) if v.get("method").is_some() && v.get("id").is_some() => {
                    return Err("写作模式不允许工具或额外权限请求".into());
                }
                Ok(v) => return Ok(v),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(LOST.into()),
            }
        }
    }
    fn call(&mut self, id: u32, method: &str, params: Value) -> Result<Value, String> {
        self.write(json!({"method":method,"id":id,"params":params}))?;
        loop {
            let mut v = self.next()?;
            if v["id"] == id {
                if v["error"].is_object() {
                    return Err(format!(
                        "Codex 请求失败（{method}），请检查授权、模型与客户端版本"
                    ));
                }
                return Ok(v["result"].take());
            }
        }
    }
    fn signed_in(&mut self) -> Result<bool, String> {
        Ok(
            self.call(1, "account/read", json!({"refreshToken":false}))?["account"]["type"]
                == "chatgpt",
        )
    }
    fn auth(&mut self, action: Action, tx: &Sender<AuthEvent>) -> Result<bool, String> {
        match action {
            Action::Check => self.signed_in(),
            Action::Logout => {
                self.call(2, "account/logout", json!({}))?;
                self.signed_in()
            }
            Action::Login => {
                let login = self.call(2, "account/login/start", json!({"type":"chatgpt"}))?;
                let url = login["authUrl"]
                    .as_str()
                    .filter(|url| trusted(url))
                    .ok_or("无效的 OpenAI 授权地址")?;
                let id = login["loginId"].as_str().ok_or("未收到登录标识")?;
                tx.send_blocking(AuthEvent::Browser(url.into()))
                    .map_err(|_| "已取消")?;
                loop {
                    let v = self.next()?;
                    if v["method"] == "account/login/completed" && v["params"]["loginId"] == id {
                        if v["params"]["success"] != true {
                            return Err("授权未完成，请重试".into());
                        }
                        return self.signed_in();
                    }
                }
            }
        }
    }

    fn chat(&mut self, body: Value, tx: &Sender<Event>) -> Result<(), String> {
        if !self.signed_in()? {
            return Err(LOGIN.into());
        }
        let model = body["model"].as_str().filter(|m| *m != "自动");
        let t=self.call(3,"thread/start",json!({"model":model,"ephemeral":true,"sandbox":"read-only","approvalPolicy":"never",
        "baseInstructions":"You are a writing assistant in Inkstone. Answer only in text. Never use tools, access files or run commands.",
        "developerInstructions":body["messages"][0]["content"]}))?;
        let id = t["thread"]["id"].as_str().ok_or(LOST)?;
        self.call(
            4,
            "turn/start",
            json!({"threadId":id,"input":turn_input(&body)?}),
        )?;
        let mut last = String::new();
        loop {
            let v = self.next()?;
            let p = &v["params"];
            if p["threadId"] != id {
                continue;
            }
            match v["method"].as_str() {
                Some("thread/tokenUsage/updated") => {
                    let metrics = &p["tokenUsage"];
                    let last = &metrics["last"];
                    if let (Some(i), Some(o)) =
                        (last["inputTokens"].as_u64(), last["outputTokens"].as_u64())
                    {
                        tx.send_blocking(Event::Usage(
                            i as usize,
                            o as usize,
                            metrics["modelContextWindow"].as_u64().map(|n| n as usize),
                        ))
                        .map_err(|_| LOST)?;
                    }
                }
                Some("item/agentMessage/delta") => {
                    if let Some(s) = p["delta"].as_str() {
                        tx.send_blocking(Event::Text(s.into())).map_err(|_| LOST)?;
                    }
                }
                Some("item/completed") if p["item"]["type"] == "agentMessage" => {
                    last = p["item"]["text"].as_str().unwrap_or("").into();
                }
                Some("turn/completed") => {
                    if p["turn"]["status"] != "completed" || last.trim().is_empty() {
                        return Err("Codex 未完成回复，请检查登录、模型和额度".into());
                    }
                    tx.send_blocking(Event::Final(last)).map_err(|_| LOST)?;
                    return Ok(());
                }
                _ => {}
            }
        }
    }
}
fn trusted(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && matches!(
                u.host_str(),
                Some("auth.openai.com" | "chatgpt.com" | "auth.chatgpt.com")
            )
    })
}
fn session(stop: Receiver<()>) -> Result<Server, String> {
    let root = super::Config::file()
        .ok_or("无法读取授权目录")?
        .with_file_name("codex");
    Server::new(stop, root)
}
pub(super) fn models() -> Result<Vec<String>, String> {
    let (_stop, cancel) = async_channel::bounded(1);
    let mut server = session(cancel)?;
    server.deadline = Instant::now() + Duration::from_secs(20);
    if !server.signed_in()? {
        return Err(LOGIN.into());
    }
    let mut models = vec!["自动".to_string()];
    let mut cursor = Value::Null;
    loop {
        let page = server.call(2, "model/list", json!({"limit":100,"cursor":cursor}))?;
        for row in page["data"].as_array().ok_or(LOST)? {
            if row["hidden"] == true {
                continue;
            }
            if let Some(name) = row["model"].as_str().or_else(|| row["id"].as_str())
                && !name.is_empty()
                && !models.iter().any(|m| m == name)
            {
                models.push(name.to_owned());
            }
        }
        if !page["nextCursor"].as_str().is_some_and(|s| !s.is_empty()) {
            break;
        }
        if cursor == page["nextCursor"] {
            return Err(LOST.into());
        }
        cursor = page["nextCursor"].clone();
    }
    Ok(models)
}
pub(super) fn authorize(action: Action) -> (Sender<()>, Receiver<AuthEvent>) {
    let (stop, cancel) = async_channel::bounded(1);
    let (tx, rx) = async_channel::bounded(2);
    std::thread::spawn(move || {
        let r = session(cancel).and_then(|mut s| s.auth(action, &tx));
        let _ = tx.send_blocking(AuthEvent::Done(r));
    });
    (stop, rx)
}
pub(super) fn start(payload: Value) -> (Sender<()>, Receiver<Event>) {
    let (stop, cancel) = async_channel::bounded(1);
    let (tx, rx) = async_channel::bounded(128);
    std::thread::spawn(move || {
        let r = session(cancel).and_then(|mut s| s.chat(payload, &tx));
        let _ = tx.send_blocking(Event::End(r));
    });
    (stop, rx)
}
#[cfg(test)]
mod tests {
    use super::{Server, trusted};
    #[test]
    fn text_turns_keep_history_without_image() {
        let body = super::super::transport::messages(
            "自动",
            false,
            &[("问题".into(), "回复".into())],
            "继续",
            "",
            false,
        );
        let input = super::turn_input(&body).unwrap();
        assert_eq!(input.as_array().unwrap().len(), 1);
        let text = input[0]["text"].as_str().unwrap();
        assert!(text.contains("问题") && text.contains("继续") && text.contains('\n'));
    }
    #[test]
    fn only_official_login() {
        assert!(trusted("https://auth.openai.com/oauth/authorize"));
        assert!(!trusted("https://auth.openai.com.fake.test/"));
        assert!(!trusted("file:///tmp/foo"));
    }
    #[test]
    #[cfg(not(feature = "layout-test"))]
    #[ignore = "requires a signed-in Inkstone account; lists models only"]
    fn browser_catalog() {
        let list = super::models().unwrap();
        assert_eq!(list[0], "自动");
        assert!(list.len() > 1);
        eprintln!("OpenAI: {} selectable models", list.len() - 1);
    }
    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "requires Codex CLI and a free local callback port"]
    fn linux_browser_flow() {
        let home = tempfile::tempdir().unwrap();
        let (_stop, rx) = async_channel::bounded(1);
        let mut server = Server::new(rx, home.path().to_owned()).unwrap();
        let login = server
            .call(
                2,
                "account/login/start",
                serde_json::json!({"type":"chatgpt"}),
            )
            .unwrap();
        assert!(login["authUrl"].as_str().is_some_and(trusted));
        let id = login["loginId"].as_str().unwrap();
        server
            .call(3, "account/login/cancel", serde_json::json!({"loginId":id}))
            .unwrap();
        assert!(!server.signed_in().unwrap());
    }
    #[test]
    #[ignore = "requires Codex CLI"]
    fn isolated_account() {
        let home = tempfile::tempdir().unwrap();
        let (_stop, rx) = async_channel::bounded(1);
        let mut server = Server::new(rx, home.path().to_owned()).unwrap();
        assert!(!server.signed_in().unwrap());
    }
}
