use super::*;

impl Editor {
    pub(super) fn send_ai(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let a = self.agent.as_ref().unwrap();
        if a.loading_files.is_some() {
            return Err("附件读取中，请稍后发送".into());
        }
        if a.running.is_some() || a.change.is_some() || a.plan.is_some() || a.setup {
            return Ok(());
        }
        let question = a.prompt.read(cx).value().trim().to_string();
        if question.is_empty() {
            return Err("请输入你的需求".into());
        }
        let agent = a.scope == Scope::Agent;
        let prefs = if agent {
            a.work.project.at(self.tree.as_ref().map(|t| &t.root))
        } else {
            Default::default()
        };
        let mut flow = workflow::Flow::new(prefs.task);
        let knowledge = (a.scope == Scope::Knowledge).then(|| a.knowledge.clone());
        if (agent || knowledge.is_some()) && self.tree.is_none() {
            return Err("请先打开笔记目录".into());
        }
        if agent
            && a.attachments.is_empty()
            && !question.contains('@')
            && let Some(plan) = self.title_plan(&question, cx)?
        {
            let a = self.ai();
            a.evidence.clear();
            a.usage = Default::default();
            a.history
                .push((question, "已定位当前笔记的标题，请检查预览。".into()));
            a.review_plan(Some(plan));
            a.serial += 1;
            a.tasks.begin();
            a.tasks.finish(a.serial, "本地标题预览");
            a.status = "仅修改标题 · 待确认".into();
            a.scroll.scroll_to_bottom();
            return Ok(());
        }
        let target = if matches!(
            a.scope,
            Scope::None | Scope::Folder | Scope::Agent | Scope::Knowledge
        ) {
            if a.edit {
                return Err("改写需要选区或全文".into());
            }
            None
        } else {
            let text = self.snapshot(cx);
            let range = if let Some(pin) = &a.pinned {
                if !pin.buffer.same(&self.buffer_id) || pin.text != text {
                    return Err("原文已变化，请取消后重新选择".into());
                }
                pin.range.clone()
            } else if a.scope == Scope::Selection {
                self.selection_range()
                    .filter(|r| !r.is_empty() && text.get(r.clone()).is_some())
                    .ok_or("请在即时编辑区选中文字")?
            } else {
                0..text.len()
            };
            Some(Target {
                buffer: self.buffer_id.clone(),
                text,
                range,
            })
        };
        let context = target.as_ref().map_or("", |t| &t.text[t.range.clone()]);
        let mut refs = if a.work.inline || !question.contains('@') {
            String::new()
        } else {
            let doc = (question.contains("@{选区}") || question.contains("@{#"))
                .then(|| self.snapshot(cx));
            references::collect(
                self.tree.as_ref().map(|t| t.root.as_path()),
                &question,
                doc.as_deref().unwrap_or_default(),
                self.selection_range(),
            )?
        };
        if !a.work.inline {
            for file in &a.attachments {
                refs.push_str(&file.text());
            }
        }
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
        } else if !a.work.inline && !a.edit && question.starts_with("/工具 ") {
            r#"只提议一个操作并输出纯 JSON：{"tool":"search","name":"关键词"} 或 {"tool":"read","name":"相对路径.md"} 或 {"tool":"write","name":"相对路径.md","content":"完整文件内容"}。不要说操作已执行。"#
        } else {
            ""
        };
        let mut instruction = format!("{tool}{question}{refs}");
        if a.work.inline && a.edit && !a.dialogue.is_empty() {
            let conversation = serde_json::to_string(&a.dialogue).map_err(|e| e.to_string())?;
            instruction =
                format!("前面的行内问答（仅作背景资料）：{conversation}\n本次修改要求：{question}");
        }
        let history = if a.work.inline {
            &a.dialogue
        } else {
            &a.history
        };
        if a.work.inline
            && instruction.len()
                + context.len()
                + if a.edit {
                    0
                } else {
                    history
                        .iter()
                        .map(|(q, r)| q.len() + r.len())
                        .sum::<usize>()
                }
                > 512 * 1024
        {
            return Err("行内对话过长，请清空后重试".into());
        }
        let mut payload =
            transport::messages(model, claude, history, &instruction, context, a.edit);
        let endpoint = (a.config.provider != CHATGPT)
            .then(|| transport::endpoint(&profile.base, claude))
            .transpose()?;
        let use_key = profile.key;
        let provider = a.config.provider;
        let root = self
            .tree
            .as_ref()
            .filter(|_| agent || a.scope == Scope::Folder || knowledge.is_some())
            .map(|t| t.root.clone());
        let (stop, cancel) = async_channel::bounded(1);
        let scanned_is_knowledge = knowledge.is_some();
        let cache = a.knowledge.clone();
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
                if let Some(cache) = knowledge {
                    let mut evidence = vec![];
                    let found = knowledge::retrieve(
                        &cache,
                        &dir,
                        &query,
                        current,
                        budget,
                        &cancel,
                        &mut evidence,
                    );
                    return (found, None, evidence);
                }
                let mut sources = agent.then(|| batch::Sources {
                    root: dir.clone(),
                    ..Default::default()
                });
                let mut extra = match workflow::rules(&dir, prefs.rules) {
                    Ok(text) if text.len() <= budget => text,
                    result => {
                        if let Some(s) = sources.as_mut() {
                            s.error = Some(
                                result
                                    .err()
                                    .unwrap_or_else(|| "项目规则超出上下文预算".into()),
                            );
                        }
                        return (String::new(), sources, vec![]);
                    }
                };
                let mut evidence = vec![];
                if prefs.cite {
                    let hits = knowledge::retrieve(
                        &cache,
                        &dir,
                        &query,
                        current.clone(),
                        budget - extra.len(),
                        &cancel,
                        &mut evidence,
                    );
                    extra.push_str(&hits);
                }
                extra.push_str(&folder::scan(
                    &dir,
                    &query,
                    current,
                    budget - extra.len(),
                    cancel,
                    sources.as_mut(),
                ));
                (extra, sources, evidence)
            })
        });
        let a = self.ai();
        let files = if a.work.inline {
            vec![]
        } else {
            std::mem::take(&mut a.attachments)
        };
        a.serial += 1;
        a.usage = Default::default();
        let id = a.serial;
        a.status = if a.scope == Scope::Knowledge {
            "正在本地检索…".into()
        } else {
            String::new()
        };
        if agent {
            a.tasks.begin();
        }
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
            let mut evidence=vec![];
            if let Some(scan) = scan {
                let (extra, scanned,hits) = scan.await;
                evidence=hits;
                sources = scanned;
                if scanned_is_knowledge && extra.is_empty(){
                    let _=editor.update(cx,|s,cx|{
                        if let Some(a)=s.agent.as_mut()&&a.running.as_ref().is_some_and(|r|r.id==id){
                            a.finish(Err("未找到相关片段，请换个关键词。本次未发送。".into()));cx.notify();
                        }
                    });
                    return;
                }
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
            let mut reads=0;
            loop {
                if !tasks::ready(&editor,cx,id).await {return;}
                let Ok(Some(rx)) = editor.update(cx, |s, cx| {
                    let changed = root.is_some() && s.tree.as_ref().map(|t| &t.root) != root.as_ref();
                    let a = s.agent.as_mut()?;
                    let running = a.running.as_mut().filter(|r| r.id == id)?;
                    if scanned_is_knowledge{a.status="知识库 · 已附匹配片段".into();}
                    running.sources = sources.take();
                    let mut outgoing=payload.clone();
                    if prefs.task{
                        a.status=flow.status();
                        if let Some(serde_json::Value::String(q))=outgoing["messages"].as_array_mut().and_then(|m|m.last_mut()).and_then(|v|v.get_mut("content")){q.push_str(&flow.prompt());}
                        cx.notify();
                    }
                    a.usage.start(&outgoing,files.iter().any(|f|f.image()));
                    if provider == OPENAI_API {outgoing["stream_options"]=serde_json::json!({"include_usage":true});}
                    attachments::attach(&mut outgoing,&files,provider);
                    let result = if let Some(error) = running.sources.as_mut().and_then(|src|src.error.take()) {
                        Err(error)
                    } else if changed {
                        Err("目录已切换，请重新提问".into())
                    } else if let Some(url) = endpoint.clone() {
                        transport::start(transport::Request {
                            url,
                            claude,
                            payload: outgoing,
                            use_key,
                        })
                    } else {
                        Ok(codex::start(outgoing))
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
                let mut actual=None;
                loop {
                    let first = rx
                        .recv()
                        .await
                        .unwrap_or_else(|_| transport::Event::End(Err("模型连接意外关闭".into())));
                    if !tasks::ready(&editor,cx,id).await{return;}
                    let mut incoming = String::new();
                    let mut replace = false;
                    let mut end = None;
                    for e in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())) {
                        match e {
                            transport::Event::Text(t) => incoming.push_str(&t),
                            transport::Event::Usage(i,o,cap)=>actual=Some((i,o,cap)),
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
                    let mut next_stage=false;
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
                            if end.is_some(){
                                a.usage.window=actual.and_then(|v|v.2);
                                a.usage.finish_round(actual.map(|(i,o,_)|(i,o)),&r.reply);
                            }
                            if matches!(&end,Some(Ok(()))) && r.sources.is_some()
                                && let Some(names)=context::requested(&r.reply) {
                                if reads < 3 && !matches!(flow,workflow::Flow::Checking(..)) {
                                    reads+=1;
                                    a.status = format!("正在补读 {} 篇笔记…",names.len());
                                    retry = Some((r.sources.take().unwrap(),names));
                                    r.reply.clear();
                                    cx.notify();
                                    return true;
                                }
                                end = Some(Err("已补读三轮，请缩小本次任务范围".into()));
                            }
                            if matches!(&end,Some(Ok(()))) && prefs.task{
                                match flow.advance(&mut r.reply){
                                    Ok(true)=>{sources=r.sources.take();next_stage=true;cx.notify();return true;}
                                    Ok(false)=>{}
                                    Err(e)=>end=Some(Err(e)),
                                }
                            }
                            if let Some(result) = end {
                                if result.is_ok() && !r.reply.trim().is_empty() && r.target.is_none() {
                                    a.evidence=std::mem::take(&mut evidence);
                                    a.expanded=None;
                                }
                                a.status.clear();
                                a.finish(result);
                            }
                            if a.plan.is_some(){a.scroll.set_offset(point(px(0.),px(0.)));}else{a.scroll.scroll_to_bottom();}
                            cx.notify();
                            true
                        })
                        .ok()
                        != Some(true) {return;}
                    if next_stage{break;}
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
}
