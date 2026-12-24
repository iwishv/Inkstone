use super::*;
use codex::{Action, AuthEvent};
use serde_json::Value;
impl Agent {
    pub(super) fn refresh_catalog(&mut self, cx: &mut Context<Editor>) {
        if self.catalog.is_some() || self.config.profiles[CHATGPT].models.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async { codex::models() });
        self.catalog = Some(cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = editor.update(cx, |s, cx| {
                let a = s.ai();
                a.catalog = None;
                match result {
                    Ok(mut models) => {
                        if a.config.provider == CHATGPT {
                            let selected = a.config.profile().models.get(a.config.model).cloned();
                            if let Some(name) = selected {
                                if !models.contains(&name) {
                                    models.push(name.clone());
                                }
                                a.config.model =
                                    models.iter().position(|m| m == &name).unwrap_or(0);
                            }
                        }
                        a.config.profiles[CHATGPT].models = models;
                        a.catalog_loaded = true;
                    }
                    Err(e) if a.menu == Some(ChatMenu::Models) => a.status = e,
                    Err(_) => {}
                }
                cx.notify();
            });
        }));
    }
    pub(super) fn authorize(&mut self, action: Action, cx: &mut Context<Editor>) {
        self.stop();
        let id = self.serial;
        self.connected = false;
        let (stop, events) = codex::authorize(action);
        self.auth = Some(stop);
        self.status = "正在连接 Codex…".into();
        cx.spawn(async move |editor, cx| {
            while let Ok(event) = events.recv().await {
                if editor
                    .update(cx, |s, cx| {
                        let a = s.ai();
                        if a.serial != id || a.auth.is_none() {
                            return false;
                        }
                        match event {
                            AuthEvent::Browser(url) => {
                                cx.open_url(&url);
                                a.status = "请在浏览器中授权，完成后自动返回登录状态".into();
                            }
                            AuthEvent::Done(result) => {
                                a.auth = None;
                                a.connected = matches!(result, Ok(true));
                                if matches!(action, Action::Logout) && matches!(result, Ok(false)) {
                                    a.history.clear();
                                    a.change = None;
                                }
                                a.status = match result {
                                    Ok(true) => "已登录 ChatGPT · 点击保存并使用".into(),
                                    Ok(false) => "尚未登录 ChatGPT".into(),
                                    Err(e) => e,
                                };
                            }
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub(super) fn save_browser(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Editor>,
    ) -> Result<(), String> {
        let mut c = self.config.clone();
        c.provider = CHATGPT;
        if self.config.provider != CHATGPT {
            c.model = 0;
        }
        let models = &self.config.profiles[CHATGPT].models;
        c.profiles[CHATGPT] = Profile {
            base: SERVICES[CHATGPT].1.into(),
            models: if models.is_empty() {
                vec!["自动".into()]
            } else {
                models.clone()
            },
            key: false,
        };
        c.commands = std::array::from_fn(|i| self.commands[i].read(cx).value().to_string());
        c.save()?;
        self.switch(c);
        self.prompt.update(cx, |v, cx| v.focus(w, cx));
        Ok(())
    }
    pub(super) fn discover(&mut self, cx: &mut Context<Editor>) {
        let i = self.editing;
        let base = self
            .base
            .read(cx)
            .value()
            .trim()
            .trim_end_matches('/')
            .to_string();
        if !(1..=4).contains(&i) || base != SERVICES[i].1 {
            self.status = "仅支持官方地址，其他地址请手动填写模型 ID".into();
            return;
        }
        let key = self.key.read(cx).value().trim().to_string();
        let profile = &self.config.profiles[i];
        if key.is_empty() && (!profile.key || profile.base.trim_end_matches('/') != base) {
            self.status = "请先填写官方 API Key".into();
            return;
        }
        self.stop();
        let id = self.serial;
        self.fetching = true;
        self.status = "正在获取官方模型…".into();
        let task = cx.background_executor().spawn(async move {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| String::from("无法启动网络任务"))?
                .block_on(fetch(i, base, key))
        });
        cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = editor.update(cx, |s, cx| {
                let a = s.ai();
                if a.serial != id {
                    return;
                }
                a.fetching = false;
                match result {
                    Err(e) => a.status = e,
                    Ok((models, balance)) => {
                        a.balance = balance;
                        a.status = format!("已获取 {} 个模型，请选择后保存", models.len());
                        a.offers = models;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn models(v: &Value, i: usize) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(list) = v["data"].as_array() {
        for m in list {
            let Some(name) = m["id"].as_str() else {
                continue;
            };
            if i == 1 && !name.starts_with("gpt-") && !name.starts_with('o') {
                continue;
            }
            if [
                "embedding",
                "image",
                "tts",
                "realtime",
                "audio",
                "transcribe",
                "moderation",
                "preview-tts",
            ]
            .iter()
            .any(|k| name.contains(k))
            {
                continue;
            }
            out.push(name.to_owned());
        }
    }
    out.sort();
    out.dedup();
    out
}
fn balance(v: &Value) -> String {
    v["balance_infos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            Some(format!(
                "{} {}",
                b["currency"].as_str()?,
                b["total_balance"].as_str()?
            ))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
async fn get(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let mut res = req
        .send()
        .await
        .map_err(|_| "连接官方服务失败，请检查网络")?;
    if !res.status().is_success() {
        return Err(format!(
            "HTTP {} · 请检查 API Key 和权限",
            res.status().as_u16()
        ));
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "接收数据失败")? {
        if data.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err("返回数据过大".into());
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "官方接口响应格式错误".into())
}

async fn fetch(i: usize, base: String, key: String) -> Result<(Vec<String>, String), String> {
    let url = transport::endpoint(&base, i == 2)?;
    let key = if key.is_empty() {
        transport::load_key(url.as_str())?
    } else {
        key
    };
    let http = reqwest::Client::builder()
        .redirect_policy(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "无法启动模型查询")?;
    let req = http.get(format!("{base}/models"));
    let req = if i == 2 {
        req.header("x-api-key", &key)
            .header("anthropic-version", "2023-06-01")
            .query(&[("limit", "100")])
    } else {
        req.bearer_auth(&key)
    };
    let ids = models(&get(req).await?, i);
    if ids.is_empty() {
        return Err("该账户未返回可用模型".into());
    }
    let money = if i == 4 {
        get(http
            .get("https://api.deepseek.com/user/balance")
            .bearer_auth(&key))
        .await
        .map(|v| balance(&v))
        .unwrap_or_else(|_| "查询失败".into())
    } else {
        String::new()
    };
    Ok((ids, money))
}
#[cfg(test)]
mod tests {
    use super::{balance, models};
    use serde_json::json;
    #[test]
    fn official_data() {
        assert_eq!(
            models(
                &json!({"data":[{"id":"gpt-example"},{"id":"gpt-image-test"}]}),
                1
            ),
            ["gpt-example"]
        );
        assert_eq!(
            balance(&json!({"balance_infos":[{"currency":"CNY","total_balance":"18.00"}]})),
            "CNY 18.00"
        );
    }
}
