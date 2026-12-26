use super::*;
use crate::agent::{
    batch::Batch,
    work::{self, Pending},
};
use reqwest::{Client, StatusCode, Url};
use std::time::Duration;
#[derive(Clone)]
struct Account {
    url: Url,
    user: String,
    password: String,
}
#[derive(Clone)]
pub(super) struct Comparison {
    name: String,
    url: Url,
    user: String,
    local: Option<String>,
    remote: Option<String>,
    tag: Option<String>,
}
fn endpoint(base: &str, name: &str) -> Result<Url, String> {
    let mut url = Url::parse(base.trim()).map_err(|_| "请输入完整的 HTTPS 目录地址")?;
    let local = cfg!(test) && url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
    if (!local && url.scheme() != "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("只支持无内嵌账号、查询参数或片段的 HTTPS 目录地址".into());
    }
    if !workspace::note(Path::new(name))
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || name.split('/').any(|p| p.is_empty() || p.starts_with('.'))
    {
        return Err("请填写非隐藏的 .md、.markdown 或 .txt 相对路径".into());
    }
    url.path_segments_mut()
        .map_err(|_| "目录地址无效")?
        .pop_if_empty()
        .extend(name.split('/'));
    Ok(url)
}
fn local(root: &Path, name: &str) -> Result<Option<String>, String> {
    let path = work::resolve(root, name)?;
    if !path.try_exists().map_err(|_| "无法检查笔记")? {
        return Ok(None);
    }
    work::read(&path).map(Some)
}
fn client() -> Result<Client, String> {
    let mut builder = Client::builder();
    if cfg!(test) {
        builder = builder.no_proxy();
    }
    builder
        .redirect_policy(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| "无法初始化连接".into())
}
async fn get(account: &Account) -> Result<(Option<String>, Option<String>), String> {
    let mut res = client()?
        .get(account.url.clone())
        .basic_auth(&account.user, Some(&account.password))
        .send()
        .await
        .map_err(|_| "无法连接，请检查地址和证书")?;
    if res.status() == StatusCode::NOT_FOUND {
        return Ok((None, None));
    }
    if res.status() != StatusCode::OK {
        return Err(format!("读取失败：{}", res.status()));
    }
    let tag = res
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.starts_with('"') && v.ends_with('"') && v.len() >= 2)
        .map(str::to_owned);
    let mut buf = vec![];
    while let Some(chunk) = res.chunk().await.map_err(|_| "读取中断")? {
        if buf.len() + chunk.len() > 524288 {
            return Err("远端文件超过 512 KiB".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok((
        Some(String::from_utf8(buf).map_err(|_| "远端不是 UTF-8 文本")?),
        tag,
    ))
}
async fn upload(a: &Account, c: &Comparison) -> Result<(), String> {
    let mut req = client()?
        .put(a.url.clone())
        .basic_auth(&a.user, Some(&a.password))
        .header("Content-Type", "text/plain; charset=utf-8");
    req = if c.remote.is_none() {
        req.header("If-None-Match", "*")
    } else {
        req.header(
            "If-Match",
            c.tag.as_ref().ok_or("缺少强 ETag，禁止覆盖")?.as_str(),
        )
    };
    let res = req
        .body(c.local.clone().ok_or("没有本地笔记")?)
        .send()
        .await
        .map_err(|_| "上传结果未知，请重新比较")?;
    match res.status().as_u16() {
        200 | 201 | 204 => Ok(()),
        409 | 412 => Err("远端已变化或目录不存在，请重新比较".into()),
        n => Err(format!("上传失败：HTTP {n}")),
    }
}
#[derive(Clone, Copy, PartialEq)]
enum SyncMode {
    Compare,
    Upload,
    Download,
}
use self::SyncMode::*;
impl Editor {
    fn sync_note(&mut self, action: SyncMode, cx: &mut Context<Self>) -> Result<(), String> {
        let e = &self.settings.extras;
        if e.busy {
            return Ok(());
        }
        let root = e.root.clone().ok_or("请先打开本地目录")?;
        if self.tree.as_ref().map(|t| &t.root) != Some(&root) {
            return Err("本地目录已切换，请重开面板".into());
        }
        let name = e.value(3, cx).trim().to_owned();
        let account = Account {
            url: endpoint(&e.value(0, cx), &name)?,
            user: e.value(1, cx),
            password: e.value(2, cx),
        };
        let path = work::resolve(&root, &name)?;
        let before = local(&root, &name)?;
        if !self.tabs.batch_ready(&path, before.as_deref(), false)
            || (self.path.as_ref() == Some(&path)
                && (self.dirty || Some(self.snapshot(cx)) != before))
        {
            return Err("本地笔记有未保存内容或外部更改，请先处理".into());
        }
        let previous = e.compare.clone();
        if action != Compare {
            let c = previous.as_ref().ok_or("请先比较")?;
            if c.name != name || c.user != account.user || c.url != account.url || c.local != before
            {
                return Err("配置或笔记已变化，请重新比较".into());
            }
        }
        let id = e.generation;
        let e = &mut self.settings.extras;
        e.busy = true;
        e.compare = None;
        e.notice = "正在连接…".into();
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "无法启动连接".to_owned())?;
            rt.block_on(async {
                let (remote, tag) = get(&account).await?;
                if let Some(c) = previous.filter(|_| action != Compare) {
                    if remote != c.remote || tag != c.tag {
                        return Err("远端已变化，请重新比较".to_owned());
                    }
                    if action == Upload {
                        upload(&account, &c).await?;
                    }
                }
                Ok(Comparison {
                    name,
                    url: account.url,
                    user: account.user,
                    remote,
                    tag,
                    local: before,
                })
            })
        });
        let weak = cx.weak_entity();
        let window = self.settings.extras.window.ok_or("窗口已关闭")?;
        cx.spawn(async move |_, cx| {
            let result = job.await;
            let _ = window.update(cx, |_, w, cx| {
                let _ = weak.update(cx, |s, cx| {
                    if s.settings.extras.generation != id {
                        return;
                    }
                    s.settings.extras.busy = false;
                    s.settings.extras.notice = match result {
                        Err(e) => e,
                        Ok(_) if action == Upload => "上传成功，请重新比较确认".into(),
                        Ok(c) if action == Download => {
                            if let Some(new) = c.remote {
                                let batch = Batch {
                                    root: root.clone(),
                                    files: vec![Pending {
                                        root,
                                        name: c.name,
                                        old: c.local,
                                        new,
                                    }],
                                };
                                match s.commit_files(&batch, false, w, cx) {
                                    Ok(()) => {
                                        w.focus(&s.settings.focus);
                                        "已写入本地".into()
                                    }
                                    Err(e) => e,
                                }
                            } else {
                                "远端文件不存在".into()
                            }
                        }
                        Ok(c) => {
                            let status = if c.local.is_none() && c.remote.is_none() {
                                "两端均无此文件"
                            } else if c.local == c.remote {
                                "两端一致"
                            } else {
                                "内容不同，选择同步方向"
                            };
                            s.settings.extras.compare = Some(c);
                            status.into()
                        }
                    };
                    cx.notify();
                });
            });
        })
        .detach();
        Ok(())
    }
    pub(super) fn dav_panel(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.settings.extras;
        let action = |label: &'static str, mode, cx: &mut Context<Self>| {
            button(label).on_click(cx.listener(move |s, _, _, cx| {
                if let Err(m) = s.sync_note(mode, cx) {
                    s.settings.extras.notice = m;
                    cx.notify();
                }
            }))
        };
        let mut d = extras::stack()
            .child("手动同步单篇笔记 · 账号密码仅本次使用")
            .child(e.field(0))
            .child(e.field(1))
            .child(e.field(2))
            .child(e.field(3))
            .child(action("比较本地与远端", Compare, cx));
        if let Some(c) = &e.compare
            && c.local != c.remote
        {
            d = d.child(c.name.clone());
            if c.local.is_some() {
                d = if c.remote.is_none() || c.tag.is_some() {
                    d.child(action(
                        if c.remote.is_none() {
                            "上传新笔记"
                        } else {
                            "用本地覆盖远端"
                        },
                        Upload,
                        cx,
                    ))
                } else {
                    d.child("服务器未返回强 ETag，不允许覆盖远端")
                };
            }
            if c.remote.is_some() {
                d = d.child(action(
                    if c.local.is_none() {
                        "下载新笔记"
                    } else {
                        "用远端覆盖本地"
                    },
                    Download,
                    cx,
                ));
            }
            for (label, content) in [("本地", &c.local), ("远端", &c.remote)] {
                if let Some(t) = content {
                    d = d
                        .child(panel::section(label))
                        .child(div().text_xs().bg(ink::sidebar()).p_2().child(t.clone()));
                }
            }
        }
        d
    }
}
#[cfg(test)]
mod tests {
    use super::{Account, Comparison, endpoint, get, upload};
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    #[test]
    fn scoped_url() {
        for bad in [
            "../outside.md",
            "/abc.md",
            ".env",
            "dir/.notes.md",
            "file.exe",
        ] {
            assert!(endpoint("https://example.org/dav", bad).is_err());
        }
        assert!(endpoint("http://example.org", "x.md").is_err());
        assert_eq!(
            endpoint("https://example.org/dav", "a b/x#.md")
                .unwrap()
                .path(),
            "/dav/a%20b/x%23.md"
        );
    }
    #[test]
    fn conditional_sync() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/dav", server.local_addr().unwrap());
        let mock = std::thread::spawn(move || {
            for (i, status) in ["200 OK", "412 Precondition Failed", "201 Created"]
                .iter()
                .enumerate()
            {
                let (mut stream, _) = server.accept().unwrap();
                let mut bytes = vec![];
                let mut buf = [0; 1024];
                while !bytes.windows(4).any(|r| r == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend(&buf[..n]);
                }
                let headers = String::from_utf8(bytes).unwrap().to_ascii_lowercase();
                if i == 0 {
                    assert!(headers.starts_with("get /dav/a.md"));
                }
                if i == 1 {
                    assert!(headers.contains("if-match: \"r1\""));
                }
                if i == 2 {
                    assert!(headers.contains("if-none-match: *"));
                }
                write!(stream,"HTTP/1.1 {status}\r\nETag: \"r1\"\r\nContent-Length: 3\r\nConnection: close\r\n\r\nold").unwrap();
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let a = Account {
                url: endpoint(&base, "a.md").unwrap(),
                user: "test".into(),
                password: "fixture".into(),
            };
            let (remote, tag) = get(&a).await.unwrap();
            assert_eq!(remote.as_deref(), Some("old"));
            let mut c = Comparison {
                name: "a.md".into(),
                url: a.url.clone(),
                user: a.user.clone(),
                local: Some("new".into()),
                remote,
                tag,
            };
            assert!(upload(&a, &c).await.unwrap_err().contains("远端已变化"));
            c.remote = None;
            c.tag = None;
            upload(&a, &c).await.unwrap();
        });
        mock.join().unwrap();
    }
}
