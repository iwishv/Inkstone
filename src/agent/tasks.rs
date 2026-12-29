use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Center {
    pub open: bool,
    pub history: std::collections::VecDeque<String>,
    start: Option<Instant>,
    resume: Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>,
}

impl Center {
    pub fn begin(&mut self) {
        self.start = Some(Instant::now());
        self.resume = None;
        self.open = false;
    }
    pub fn finish(&mut self, id: u64, status: &str) {
        self.resume = None;
        if let Some(start) = self.start.take() {
            self.history.truncate(19);
            self.history.push_front(format!(
                "#{id} · {status} · {:.1} 秒",
                start.elapsed().as_secs_f32()
            ));
        }
    }
    pub fn paused(&self) -> bool {
        self.resume.is_some()
    }
    pub fn toggle(&mut self) {
        if let Some((tx, _)) = self.resume.take() {
            let _ = tx.try_send(());
        } else {
            self.resume = Some(async_channel::bounded(1));
        }
    }
}

pub(super) async fn ready(editor: &WeakEntity<Editor>, cx: &mut gpui::AsyncApp, id: u64) -> bool {
    loop {
        let Ok(Some(wait)) = editor.update(cx, |s, _| {
            let a = s.agent.as_ref()?;
            a.running.as_ref().filter(|r| r.id == id)?;
            Some(a.tasks.resume.as_ref().map(|(_, rx)| rx.clone()))
        }) else {
            return false;
        };
        let Some(wait) = wait else {
            return true;
        };
        if wait.recv().await.is_err() {
            return false;
        }
    }
}
impl Editor {
    pub(super) fn task_list(&self, cx: &mut Context<Self>) -> Div {
        let center = &self.agent.as_ref().unwrap().tasks;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                button(if center.open {
                    "收起任务中心"
                } else {
                    "任务中心"
                })
                .on_click(cx.listener(|s, _, _, cx| {
                    let t = &mut s.ai().tasks;
                    t.open = !t.open;
                    cx.notify();
                })),
            )
            .when(center.open, |d| {
                d.child(crate::locale::tr("本窗口最近 20 次 Agent 请求 · 不存正文"))
                    .when(center.history.is_empty(), |d| {
                        d.child(crate::locale::tr("暂无任务记录"))
                    })
                    .children(
                        center
                            .history
                            .iter()
                            .map(|s| div().text_xs().child(s.clone())),
                    )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::Center;
    #[test]
    fn paused_work_resumes_or_is_dropped_on_cancel() {
        let mut c = Center::default();
        c.begin();
        c.toggle();
        assert!(c.resume.is_some());
        c.toggle();
        assert!(c.resume.is_none());
        c.toggle();
        c.finish(2, "已取消");
        assert!(c.resume.is_none());
        assert!(c.history[0].contains("已取消"));
    }
}
