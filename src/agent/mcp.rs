use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default, rename = "allowedTools")]
    allowed_tools: Vec<String>,
}
pub(super) struct Call {
    server: Server,
    request: Value,
}
impl Call {
    pub(super) fn prepare(config: &str, query: &str) -> Result<Self, String> {
        if query.len() > 16384 {
            return Err("参数超过 16 KiB".into());
        }
        let (alias, rest) = query
            .trim()
            .split_once(char::is_whitespace)
            .unwrap_or((query.trim(), ""));
        let settings: Value = serde_json::from_str(config).map_err(|_| "mcp.json 格式错误")?;
        let server: Server = serde_json::from_value(settings["mcpServers"][alias].clone())
            .map_err(|_| "请检查服务名、command 和 args")?;
        if !server.command.is_absolute() {
            return Err("MCP 程序必须用绝对路径".into());
        }
        let request = if rest.is_empty() {
            json!({"method":"tools/list","params":{}})
        } else {
            let (name, raw) = rest
                .trim()
                .split_once(char::is_whitespace)
                .unwrap_or((rest.trim(), "{}"));
            if !server.allowed_tools.iter().any(|allowed| allowed == name) {
                return Err("该工具不在 mcp.json 的 allowedTools 名单中".into());
            }
            let args: Value = serde_json::from_str(raw).map_err(|_| "工具参数应为 JSON 对象")?;
            if !args.is_object() {
                return Err("参数必须是对象".into());
            }
            json!({"method":"tools/call","params":{"name":name,"arguments":args}})
        };
        Ok(Self { server, request })
    }
    pub(super) fn preview(&self) -> String {
        format!(
            "启动 {} {}\n{}",
            self.server.command.display(),
            json!(self.server.args),
            self.request
        )
    }
    pub(super) fn run(self) -> Result<String, String> {
        let dir = super::Config::file()
            .and_then(|p| p.parent().map(PathBuf::from))
            .ok_or("没有配置目录")?;
        let mut cmd = Command::new(&self.server.command);
        cmd.args(&self.server.args).current_dir(dir).env_clear();
        for k in [
            "HOME",
            "PATH",
            "LANG",
            "USERPROFILE",
            "SystemRoot",
            "TMPDIR",
            "TEMP",
            "APPDATA",
        ] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "无法启动 MCP 程序")?;
        let input = child.stdout.take().unwrap();
        let output = child.stdin.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(self.exchange(BufReader::new(input), output));
        });
        let result = rx.recv_timeout(Duration::from_secs(25));
        let _ = child.kill();
        let _ = child.wait();
        result.map_err(|_| "MCP 未及时响应，操作可能已执行，请先检查")?
    }
    fn exchange(&self, mut reader: impl BufRead, mut writer: impl Write) -> Result<String, String> {
        let mut request = self.request.clone();
        request["id"] = json!(2);
        request["jsonrpc"] = json!("2.0");
        let mut result = Value::Null;
        for frame in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Moyink","version":env!("CARGO_PKG_VERSION")}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            request,
        ] {
            writeln!(writer, "{frame}")
                .and_then(|_| writer.flush())
                .map_err(|_| "MCP 连接中断")?;
            let Some(id) = frame.get("id") else { continue };
            loop {
                let mut line = String::new();
                let size = reader
                    .by_ref()
                    .take(1048577)
                    .read_line(&mut line)
                    .map_err(|_| "MCP 读取失败")?;
                if size == 0 || size > 1048576 {
                    return Err("MCP 连接关闭或单条消息超过 1 MiB".into());
                }
                let reply: Value = serde_json::from_str(&line).map_err(|_| "无效 MCP 响应")?;
                if reply.get("id") != Some(id) || reply.get("method").is_some() {
                    continue;
                }
                if reply.get("error").is_some() || reply["result"]["isError"] == true {
                    return Err("MCP 服务报告错误，未附加结果".into());
                }
                result = reply["result"].clone();
                if id == 1
                    && (!matches!(
                        result["protocolVersion"].as_str(),
                        Some("2025-06-18" | "2025-03-26" | "2024-11-05")
                    ) || !result["capabilities"]["tools"].is_object())
                {
                    return Err("协议不兼容或未提供工具".into());
                }
                break;
            }
        }
        let text = if let Some(items) = result["content"].as_array() {
            items
                .iter()
                .filter(|v| v["type"] == "text")
                .filter_map(|v| v["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else if result["tools"].is_array() {
            result["tools"].to_string()
        } else {
            return Err("缺少工具列表或文本结果".into());
        };
        if text.trim().is_empty() || text.len() > 131072 {
            return Err("无文本结果或超过 128 KiB".into());
        }
        Ok(text)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approved_tool_only_receives_explicit_arguments() {
        let config = json!({"mcpServers":{"library":{"command":std::env::current_exe().unwrap(),"args":[],"allowedTools":["search"]}}}).to_string();
        let config = config.as_str();
        assert!(Call::prepare(config, "library write_file {}").is_err());
        assert!(Call::prepare(config, "library").is_ok());
        let call = Call::prepare(config, r#"library search {"q":"图表"}"#).unwrap();
        let mut sent = vec![];
        let replies = concat!(
            "{\"id\":1,\"jsonrpc\":\"2.0\",\"result\":{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{\"tools\":{}}}}\n",
            "{\"id\":2,\"jsonrpc\":\"2.0\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"文献结果\"}]}}\n"
        );
        assert_eq!(
            call.exchange(replies.as_bytes(), &mut sent).unwrap(),
            "文献结果"
        );
        let data = String::from_utf8(sent).unwrap();
        let frames: Vec<Value> = data
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[1]["method"], "notifications/initialized");
        assert_eq!(
            frames[2]["params"],
            json!({"name":"search","arguments":{"q":"图表"}})
        );
        assert!(Call::prepare(config, "unconfigured search {}").is_err());
        assert!(Call::prepare(config, "library search []").is_err());
    }
}
