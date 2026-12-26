use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", socket.local_addr().unwrap());
    let mock = std::thread::spawn(move || {
        for i in 0..9 {
            let (mut conn, _) = socket.accept().unwrap();
            let mut data = vec![0; 8192];
            let mut read = 0;
            loop {
                let n = conn.read(&mut data[read..]).unwrap();
                assert_ne!(n, 0);
                read += n;
                if let Some(at) = data[..read].windows(4).position(|w| w == b"\r\n\r\n")
                    && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&data[at + 4..read])
                {
                    assert_eq!(v["model"], if i >= 2 { "local-b" } else { "local-a" });
                    assert_eq!(
                        v.to_string().contains("nested/fixture.md"),
                        i == 1 || i >= 7
                    );
                    assert_eq!(v.to_string().contains("目录测试正文"), i == 1 || i == 8);
                    if i == 7 {
                        assert!(v.to_string().contains("文件编辑 Agent"));
                    }
                    if i == 2 {
                        assert_eq!(v["messages"][2]["content"], "新内容");
                    }
                    if i == 6 {
                        assert!(v.to_string().contains("用于"));
                        assert!(v.to_string().contains("场景。"));
                        assert!(!v.to_string().contains("隐私"));
                    }
                    if i == 0 {
                        assert!(v.to_string().contains("第一段"));
                        assert!(!v.to_string().contains("私密"));
                    }
                    break;
                }
            }
            conn.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
            if i == 7 {
                let event = serde_json::json!({"choices":[{"delta":{"content":r#"{"read":["nested/fixture.md"]}"#}}]});
                write!(conn, "data: {event}\n\ndata: [DONE]\n\n").unwrap();
                continue;
            }
            if i == 8 {
                let plan = serde_json::json!({"summary":"修改并新建","edits":[
                    {"path":"nested/fixture.md","old":"目录测试正文","new":"新版正文"},
                    {"path":"result.md","old":null,"new":"新笔记"}
                ]});
                let event = serde_json::json!({"choices":[{"delta":{"content":plan.to_string()}}]});
                write!(conn, "data: {event}\n\ndata: [DONE]\n\n").unwrap();
                continue;
            }
            let parts: &[&str] = match i {
                4 => &["旧建议"],
                6 => &["动态建模场景。"],
                5 => &["一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十多余"],
                _ => &["新", "内容"],
            };
            for part in parts {
                write!(
                    conn,
                    "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{part}\"}}}}]}}\n\n"
                )
                .unwrap();
                std::thread::sleep(Duration::from_millis(if i == 3 { 350 } else { 90 }));
            }
            if i >= 2 {
                conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                assert_eq!(conn.read(&mut data).unwrap(), 0);
            } else {
                conn.write_all(b"data: [DONE]\n\n").unwrap();
            }
        }
    });
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("nested")).unwrap();
    std::fs::write(folder.path().join("nested/fixture.md"), "目录测试正文").unwrap();
    editor.update(cx, |s, cx| {
        s.tree = Some(workspace::Tree::open(folder.path().to_owned()).unwrap());
        assert!(s.agent.is_none());
        s.toggle_ai(false, false, w, cx);
        assert!(s.ai().scope == Scope::Agent);
        s.toggle_ai(false, false, w, cx);
        s.doc = "第一段\n\n私密".into();
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, w, cx);
        s.span = Some((0, "第一段".len()));
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            let mut typed = std::time::Instant::now();
            for i in 0..14 {
                if i < 9 {
                    cx.background_executor()
                        .timer(Duration::from_millis(850))
                        .await;
                }
                if i == 2 {
                    cx.update(|_, cx| {
                        editor.update(cx, |s, cx| {
                            let a = s.ai();
                            a.config.profiles[6].models[0] = "local-a".into();
                            a.menu = Some(ChatMenu::Options);
                            cx.notify();
                        })
                    })
                    .unwrap();
                    cx.update(|w, cx| {
                        let a = editor.read(cx).agent.as_ref().unwrap();
                        a.prompt.clone().update(cx, |v, cx| {
                            v.replace_and_mark_text_in_range(None, "mo", None, w, cx);
                            assert!(v.marked_text_range(w, cx).is_some());
                        });
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    cx.update(|w, cx| {
                        let a = editor.read(cx).agent.as_ref().unwrap();
                        assert!(a.running.is_none() && a.change.is_none());
                        a.prompt.clone().update(cx, |v, cx| v.unmark_text(w, cx));
                        w.dispatch_keystroke(Keystroke::parse("shift-enter").unwrap(), cx);
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    cx.update(|w, cx| {
                        let a = editor.read(cx).agent.as_ref().unwrap();
                        assert!(a.running.is_none() && a.prompt.read(cx).value().contains('\n'));
                        w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    cx.update(|_, cx| {
                        let a = editor.read(cx).agent.as_ref().unwrap();
                        if a.running.is_none() && a.change.is_none() {
                            eprintln!("Enter did not send");
                            std::process::exit(3);
                        }
                    })
                    .unwrap();
                }
                if i >= 9 {
                    let hints: &[&str] = match i {
                        9 => &["新", "新内容"],
                        10 => &["旧建议"],
                        11 => &["一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十"],
                        12 => &["动态建模"],
                        _ => &["建模"],
                    };
                    for &expected in hints {
                        while !cx
                            .update(|_, cx| editor.read(cx).hint() == Some(expected))
                            .unwrap()
                        {
                            assert!(
                                typed.elapsed() < Duration::from_secs(7),
                                "未收到流式补全 {expected}"
                            );
                            cx.background_executor()
                                .timer(Duration::from_millis(10))
                                .await;
                        }
                        eprintln!("补全 {expected}: {:?}", typed.elapsed());
                    }
                }
                if matches!(i, 2 | 5 | 6) {
                    let deadline = std::time::Instant::now() + Duration::from_secs(18);
                    while cx
                        .update(|_, cx| {
                            editor
                                .read(cx)
                                .agent
                                .as_ref()
                                .unwrap()
                                .running
                                .as_ref()
                                .is_some_and(|r| i != 6 || r.reply != "新内容")
                        })
                        .unwrap()
                    {
                        assert!(
                            std::time::Instant::now() < deadline,
                            "模型回复超时，step={i}"
                        );
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                    }
                }
                cx.update(|w, cx| {
                    if i == 0 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-shift-i").unwrap(), cx);
                    }
                    if i == 4 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-z").unwrap(), cx);
                    }
                    if i == 12 {
                        w.dispatch_keystroke(Keystroke::parse("shift-tab").unwrap(), cx);
                    }
                    if i == 9 || i == 13 {
                        assert!(editor.read(cx).focus.is_focused(w));
                        w.dispatch_keystroke(Keystroke::parse("tab").unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!("agent {i}: {:?}", s.agent.as_ref().map(|a| &a.status));
                        match i {
                            0 => {
                                assert!(s.ai_open() && s.ai().edit);
                                w.resize(size(px(710.), px(580.)));
                            }
                            1 => {
                                let a = s.ai();
                                a.configure(6, w, cx);
                                a.base.update(cx, |v, cx| v.set_value(url.clone(), w, cx));
                                a.models
                                    .update(cx, |v, cx| v.set_value("local-a, local-b", w, cx));
                                a.save_profile(w, cx).unwrap();
                                a.config.profiles[6].models[0] = "very-long-model-name-".repeat(4);
                                a.config.profiles[CHATGPT].models =
                                    vec!["自动".into(), "gpt-example".into()];
                                a.menu = Some(ChatMenu::Models);
                                let saved = serde_json::to_value(&a.config).unwrap();
                                assert!(saved.get("commands").is_none());
                                let restored: Config = serde_json::from_value(saved).unwrap();
                                assert_eq!(restored.provider, 6);
                                a.prompt.update(cx, |v, cx| {
                                    v.set_value(
                                        "请改写以下内容并保留原有段落和标题格式。".repeat(8),
                                        w,
                                        cx,
                                    );
                                    v.focus(w, cx);
                                });
                            }
                            2 => assert_eq!(s.ai().change.as_ref().unwrap().reply, "新内容"),
                            3 => {
                                s.decide(true, w, cx);
                                assert_eq!(s.snapshot(cx), "新内容\n\n私密");
                            }
                            4 => {
                                assert_eq!(s.snapshot(cx), s.saved);
                                s.ai().clear();
                                assert!(s.ai().scope == Scope::Agent);
                                s.ai().scope = Scope::Knowledge;
                                s.ai()
                                    .prompt
                                    .update(cx, |v, cx| v.set_value("解释 fixture", w, cx));
                                s.send_ai(cx).unwrap();
                            }
                            5 => {
                                assert_eq!(s.ai().history[0].1, "新内容");
                                s.ai().select_model(6, "local-b").unwrap();
                                s.ai().scope = Scope::None;
                                s.send_ai(cx).unwrap();
                            }
                            6 => {
                                assert!(s.ai().running.is_some());
                                s.ai().stop();
                            }
                            7 => {
                                assert!(s.ai().running.is_none());
                                assert_eq!(s.ai().history.len(), 1);
                                assert_eq!(s.snapshot(cx), s.saved);
                                let a = s.ai();
                                a.work.drawer = true;
                                a.work.query = Some(cx.new(|cx| InputState::new(w, cx)));
                            }
                            8 => {
                                s.toggle_ai(false, false, w, cx);
                                s.restore_doc("abc".into(), 3, w, cx);
                                s.prediction.model = Some((6, "local-b".into(), url.clone()));
                                typed = std::time::Instant::now();
                                s.replace_text_in_range(None, "d", w, cx);
                            }
                            9 => {
                                assert_eq!(s.snapshot(cx), "abcd新内容");
                                typed = std::time::Instant::now();
                                s.replace_text_in_range(None, "e", w, cx);
                            }
                            10 => {
                                typed = std::time::Instant::now();
                                s.replace_text_in_range(None, "f", w, cx);
                                assert!(s.hint().is_none());
                            }
                            11 => {
                                assert_eq!(s.snapshot(cx), "abcd新内容ef");
                                s.cancel_ai_hint();
                                s.restore_doc("隐私\n\n用场景。".into(), "隐私\n\n用".len(), w, cx);
                                typed = std::time::Instant::now();
                                s.replace_text_in_range(None, "于", w, cx);
                            }
                            12 => {
                                assert_eq!(s.snapshot(cx), "隐私\n\n用于动场景。");
                                s.replace_and_mark_text_in_range(None, "tai", None, w, cx);
                                assert!(s.hint().is_none());
                                s.replace_text_in_range(None, "态", w, cx);
                                assert_eq!(s.hint(), Some("建模"));
                            }
                            _ => {
                                assert_eq!(s.snapshot(cx), "隐私\n\n用于动态建模场景。");
                                assert!(s.hint().is_none());
                            }
                        }
                        cx.notify();
                    });
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    let a = s.ai();
                    a.new_chat(w, cx);
                    a.open = true;
                    assert!(a.scope == Scope::Agent);
                    a.prompt
                        .update(cx, |v, cx| v.set_value("修改原文并新建笔记", w, cx));
                    s.submit_prompt(w, cx);
                })
            })
            .unwrap();
            for _ in 0..100 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if cx
                    .update(|_, cx| editor.read(cx).agent.as_ref().unwrap().running.is_none())
                    .unwrap()
                {
                    break;
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    let path = folder.path().join("nested/fixture.md");
                    let result = folder.path().join("result.md");
                    assert!(!result.exists());
                    assert_eq!(s.ai().plan.as_ref().unwrap().files.len(), 2);
                    s.apply_batch(false, w, cx);
                    assert!(!result.exists());
                    s.ai().selected.insert("nested/fixture.md".into());
                    s.apply_batch(false, w, cx);
                    assert_eq!(std::fs::read_to_string(&path).unwrap(), "新版正文");
                    assert!(!result.exists());
                    s.apply_batch(true, w, cx);
                    assert_eq!(std::fs::read_to_string(path).unwrap(), "目录测试正文");
                    assert!(!result.exists());
                    eprintln!("Agent preview, apply and undo passed");
                    s.restore_doc("当前段\n\n下一段".into(), 0, w, cx);
                    s.ai()
                        .prompt
                        .update(cx, |v, cx| v.set_value("对话框草稿", w, cx));
                    s.toggle_ai(true, true, w, cx);
                    assert!(!s.show_ai_sidebar());
                    let pin = s.ai().pinned.as_ref().unwrap();
                    assert_eq!(&pin.text[pin.range.clone()], "当前段");
                    assert!(s.ai().prompt.read(cx).value().is_empty());
                });
                w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                editor.update(cx, |s, cx| {
                    assert!(s.show_ai_sidebar());
                    assert_eq!(s.ai().prompt.read(cx).value().as_ref(), "对话框草稿");
                    assert!(s.ai().scope == Scope::Agent);
                    s.mock_review(w, cx);
                    s.restore_doc("用户刚改过".into(), 0, w, cx);
                    s.decide(true, w, cx);
                    assert_eq!(s.snapshot(cx), "用户刚改过");
                    assert!(s.ai().change.is_some());
                    eprintln!("Inline draft, cancel and conflict protection passed");
                })
            })
            .unwrap();
            mock.join().unwrap();
            drop(folder);
            std::process::exit(0)
        })
        .detach();
}
