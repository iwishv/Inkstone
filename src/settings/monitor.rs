use super::*;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
static START: OnceLock<Instant> = OnceLock::new();
static FRAME: OnceLock<Duration> = OnceLock::new();
pub(crate) fn start_clock() {
    START.get_or_init(Instant::now);
}
pub(crate) fn first_frame() {
    if let Some(start) = START.get() {
        FRAME.get_or_init(|| start.elapsed());
    }
}
fn memory() -> Option<u64> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = sysinfo::get_current_pid().ok()?;
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        ProcessRefreshKind::new().with_memory(),
    );
    system.process(pid).map(|p| p.memory())
}
impl Editor {
    pub(super) fn monitor(&self, cx: &mut Context<Self>) {
        let id = self.settings.extras.generation;
        cx.spawn(async move |weak, cx| {
            loop {
                let sample = cx.background_executor().spawn(async { memory() }).await;
                if weak
                    .update(cx, |s, cx| {
                        let e = &mut s.settings.extras;
                        if e.generation != id {
                            return false;
                        }
                        if let Some(n) = sample {
                            e.peak = e.peak.max(n);
                            e.samples.push(n);
                            if e.samples.len() > 30 {
                                e.samples.remove(0);
                            }
                        } else {
                            e.notice = "系统暂未提供内存数据".into();
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }
    pub(super) fn monitor_panel(&self) -> Div {
        let e = &self.settings.extras;
        let mib = |b: u64| format!("{:.1} MiB", b as f64 / 1048576.);
        let mut chart = div()
            .flex()
            .items_end()
            .h(px(82.))
            .p_1()
            .bg(ink::sidebar())
            .gap_1();
        for n in &e.samples {
            chart = chart.child(
                div()
                    .w(px(5.))
                    .bg(ink::accent())
                    .h(px(70. * (*n as f32 / e.peak.max(1) as f32))),
            );
        }
        extras::stack()
            .child(panel::section("启动至首个窗口帧"))
            .child(
                FRAME
                    .get()
                    .map(|d| format!("{} ms", d.as_millis()))
                    .unwrap_or("测量中".into()),
            )
            .child(panel::section("进程驻留内存"))
            .child(
                e.samples
                    .last()
                    .map(|n| mib(*n))
                    .unwrap_or("采样中…".into()),
            )
            .child(chart)
            .child(format!("本次监测峰值 {}", mib(e.peak)))
            .child(
                div()
                    .text_xs()
                    .child("每 2 秒采样，最多显示最近 60 秒。离开即停止。"),
            )
            .child(panel::section("当前文档"))
            .child(format!(
                "{} 个内容块 · {} 个公式缓存",
                self.blocks.len(),
                self.math_cache.len()
            ))
    }
}
