use super::*;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
static START: OnceLock<Instant> = OnceLock::new();
static FRAME: OnceLock<Duration> = OnceLock::new();
#[derive(Default)]
pub(crate) struct Timing {
    frames: std::collections::VecDeque<f64>,
    recovery: std::collections::VecDeque<(Instant, &'static str)>,
    pub(crate) local: u64,
    pub(crate) full: u64,
    pub(crate) parse: Duration,
}
impl Timing {
    pub(crate) fn recovery_event(&mut self, label: &'static str) {
        self.recovery.truncate(9);
        self.recovery.push_front((Instant::now(), label));
    }
    pub(crate) fn recent_events(&self) -> Vec<String> {
        let mut events = vec![];
        if !self.frames.is_empty() {
            let latest = self
                .frames
                .iter()
                .rev()
                .take(8)
                .map(|v| format!("{v:.1}"))
                .collect::<Vec<_>>()
                .join(" · ");
            events.push(format!(
                "{} (ms): {latest}",
                crate::locale::tr("最近帧耗时")
            ));
        }
        events.extend(self.recovery.iter().map(|(t, label)| {
            format!(
                "-{} s · {}",
                t.elapsed().as_secs(),
                crate::locale::tr(label)
            )
        }));
        events
    }
    pub(crate) fn frame(&mut self, elapsed: Duration) {
        if self.frames.len() == 120 {
            self.frames.pop_front();
        }
        self.frames.push_back(elapsed.as_secs_f64() * 1000.);
    }
    pub(crate) fn summary(&self) -> Option<(f64, f64)> {
        let mut values: Vec<_> = self.frames.iter().copied().collect();
        if values.is_empty() {
            return None;
        }
        values.sort_unstable_by(f64::total_cmp);
        let n = values.len();
        Some((
            values.iter().sum::<f64>() / n as f64,
            values[(95 * n).div_ceil(100) - 1],
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, Timing};
    #[test]
    fn performance_recent_frames_discard_old_stalls() {
        let mut stats = Timing::default();
        for _ in 0..120 {
            stats.frame(Duration::from_millis(500));
        }
        for _ in 0..120 {
            stats.frame(Duration::from_millis(4));
        }
        assert_eq!(stats.summary(), Some((4., 4.)));
    }
}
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
        use crate::locale::{is_english, tr};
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
                    .unwrap_or(tr("测量中").into()),
            )
            .child(panel::section("进程驻留内存"))
            .child(
                e.samples
                    .last()
                    .map(|n| mib(*n))
                    .unwrap_or(tr("采样中…").into()),
            )
            .child(chart)
            .child(format!("{} {}", tr("本次监测峰值"), mib(e.peak)))
            .child(div().text_xs().child(crate::locale::tr(
                "每 2 秒采样，最多显示最近 60 秒。离开即停止。",
            )))
            .child(panel::section("编辑器 · 最近 120 帧"))
            .child(self.timing.summary().map_or_else(
                || tr("等待渲染").into(),
                |(avg, p95)| format!("{} {avg:.2} ms · P95 {p95:.2} ms", tr("平均")),
            ))
            .child(div().text_xs().child(crate::locale::tr(
                "从构建界面到正文预绘制，不含 GPU 显示时间。",
            )))
            .child(if is_english() {
                format!(
                    "Last parse {:.2} ms · {} incremental / {} full",
                    self.timing.parse.as_secs_f64() * 1000.,
                    self.timing.local,
                    self.timing.full
                )
            } else {
                format!(
                    "最近解析 {:.2} ms · 局部 {} 次 / 全量 {} 次",
                    self.timing.parse.as_secs_f64() * 1000.,
                    self.timing.local,
                    self.timing.full
                )
            })
            .child(panel::section("当前文档"))
            .child(if is_english() {
                format!(
                    "Viewport and preload: {} blocks",
                    self.layout_cache.rows().len()
                )
            } else {
                format!("视窗及预加载 {} 块", self.layout_cache.rows().len())
            })
            .child(if is_english() {
                format!(
                    "Math: {} reused · {} compiled · {} reserved",
                    self.math_cache.hits,
                    self.math_cache.jobs,
                    mib(self.math_cache.bytes as u64)
                )
            } else {
                format!(
                    "公式复用 {} 次 · 编译 {} 次 · 预留 {}",
                    self.math_cache.hits,
                    self.math_cache.jobs,
                    mib(self.math_cache.bytes as u64)
                )
            })
            .child(if is_english() {
                format!(
                    "{} blocks · {} cached formulas",
                    self.blocks.len(),
                    self.math_cache.len()
                )
            } else {
                format!(
                    "{} 个内容块 · {} 个公式缓存",
                    self.blocks.len(),
                    self.math_cache.len()
                )
            })
    }
}
