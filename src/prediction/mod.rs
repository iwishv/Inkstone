use crate::{Editor, agent::PredictionEvent};
use gpui::{Context, Task};
use std::time::{Duration, Instant};
mod cache;
mod context;
mod preview;
use preview::Preview;
pub(crate) use preview::piece;

#[derive(Default)]
pub(crate) struct Engine {
    pub(crate) cache: cache::Cache,
    pub model: Option<(usize, String, String)>,
    pub paper: bool,
    pub extended: bool,
    options: Vec<String>,
    selected: usize,
    generation: u64,
    last_request: Option<Instant>,
    preview: Option<Preview>,
    task: Option<Task<()>>,
    stop: Option<async_channel::Sender<()>>,
}

fn delay(elapsed: Option<Duration>) -> Duration {
    let debounce = Duration::from_millis(120);
    let interval = Duration::from_millis(450);
    debounce.max(interval.saturating_sub(elapsed.unwrap_or(interval)))
}

impl Engine {
    fn stop_request(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(stop) = self.stop.take() {
            let _ = stop.try_send(());
        }
        self.task = None;
    }
    fn cancel(&mut self) -> bool {
        self.stop_request();
        self.options.clear();
        self.selected = 0;
        self.preview.take().is_some()
    }
}

impl Editor {
    pub(crate) fn resume_hint(&mut self, shown: String) {
        if !shown.is_empty()
            && let Some((block, text, at)) = self.prediction_position()
        {
            self.prediction.preview = Some(Preview {
                block,
                original: text.to_owned(),
                at,
                shown,
                consumed: 0,
            });
        }
    }
    pub(crate) fn cancel_ai_hint(&mut self) -> bool {
        self.prediction.cancel()
    }

    fn prediction_position(&self) -> Option<(usize, &str, usize)> {
        let live = self.live.as_ref()?;
        let i = self.active?;
        if self.raw
            || self.span.is_some()
            || live.part.is_some()
            || live.marked.is_some()
            || !live.selection().is_empty()
            || self.proposing()
            || self.blocks.get(i)?.code
            || live
                .preview
                .iter()
                .any(|b| b.math_sources.iter().any(|r| r.contains(&live.cursor())))
        {
            return None;
        }
        Some((i, live.text(), live.cursor()))
    }

    pub(crate) fn hint(&self) -> Option<&str> {
        let p = self.prediction.preview.as_ref()?;
        let (i, text, pos) = self.prediction_position()?;
        (p.matches(i, text, pos) && !p.remaining().is_empty()).then(|| p.remaining())
    }

    pub(crate) fn cycle_hint(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.hint().is_none() {
            return;
        }
        let engine = &mut self.prediction;
        let n = engine.options.len();
        if n < 2 {
            return;
        }
        engine.selected = (engine.selected + if back { n - 1 } else { 1 }) % n;
        let p = engine.preview.as_mut().unwrap();
        p.shown.clone_from(&engine.options[engine.selected]);
        self.message = format!(
            "补全 {}/{} · Tab 接受 · Shift+Tab 分步",
            engine.selected + 1,
            n
        );
        cx.notify();
    }

    pub(crate) fn prediction_changed(&mut self, typed: bool, cx: &mut Context<Self>) {
        if self.prediction.model.is_none() {
            return;
        }
        if self.proposing() {
            self.cancel_ai_hint();
            return;
        }
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            // Hide while composing. Keep the last stable suggestion for IME commit.
            self.prediction.stop_request();
            return;
        }
        if typed
            && let (Some(i), Some(l), Some(p)) =
                (self.active, &self.live, &mut self.prediction.preview)
            && self.span.is_none()
            && l.selection().is_empty()
            && p.advance(i, l.text(), l.cursor())
        {
            let prefix = &p.shown[..p.consumed];
            self.prediction
                .options
                .retain(|v| v.starts_with(prefix) && v.len() > prefix.len());
            self.prediction.selected = self
                .prediction
                .options
                .iter()
                .position(|v| *v == p.shown)
                .unwrap_or(0);
            if p.remaining().is_empty() && self.prediction.stop.is_none() {
                self.cancel_ai_hint();
            }
            return;
        }
        self.cancel_ai_hint();
        if !typed {
            return;
        }
        let Some((block, text, at)) = self.prediction_position() else {
            return;
        };
        if text.trim().len() < 3 {
            return;
        }
        let original = text.to_owned();
        let engine = &mut self.prediction;
        if let Some(options) = engine.cache.lookup(
            &self.buffer_id,
            engine.model.as_ref().unwrap(),
            block,
            &original,
            at,
            engine.paper.then_some(&self.blocks[..]),
            engine.extended,
        ) {
            engine.preview = Some(Preview {
                block,
                original,
                at,
                shown: options[0].clone(),
                consumed: 0,
            });
            engine.options = options;
            cx.notify();
            return;
        }
        engine.preview = Some(Preview {
            block,
            original,
            at,
            shown: String::new(),
            consumed: 0,
        });
        let generation = engine.generation;
        let wait = delay(engine.last_request.map(|t| t.elapsed()));
        engine.task = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(wait).await;
            let Ok(Some(rx)) = editor.update(cx, |s, cx| {
                if s.prediction.generation != generation {
                    return None;
                }
                let (i, text, pos) = s.prediction_position()?;
                if !s.prediction.preview.as_ref()?.matches(i, text, pos) {
                    return None;
                }
                let context =
                    context::input(text, pos, s.prediction.paper.then_some((&s.blocks, i)));
                let request = s.agent.as_ref()?.prediction_request(
                    s.prediction.model.as_ref()?,
                    &context,
                    s.prediction.extended,
                );
                s.prediction.last_request = Some(Instant::now());
                match request {
                    Ok((stop, rx)) => {
                        s.prediction.stop = Some(stop);
                        Some((
                            rx,
                            context,
                            s.buffer_id.clone(),
                            s.prediction.model.clone()?,
                            s.prediction.extended,
                        ))
                    }
                    Err(e) => {
                        s.prediction.preview = None;
                        s.message = format!("补全失败：{e}");
                        cx.notify();
                        None
                    }
                }
            }) else {
                return;
            };
            let (rx, context, buffer, model, extended) = rx;
            let mut output = String::new();
            while let Ok(event) = rx.recv().await {
                let result = match event {
                    PredictionEvent::Usage(..) => continue,
                    PredictionEvent::Text(chunk) => {
                        output.push_str(&chunk);
                        None
                    }
                    PredictionEvent::Final(value) => {
                        output = value;
                        None
                    }
                    PredictionEvent::End(result) => Some(result),
                };
                let keep = editor.update(cx, |s, cx| {
                    if s.prediction.generation != generation {
                        return false;
                    }
                    let valid = s.prediction_position().is_some_and(|(i, t, pos)| {
                        s.prediction
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.matches(i, t, pos))
                    });
                    let engine = &mut s.prediction;
                    let done = if valid && engine.extended {
                        let p = engine.preview.as_mut().unwrap();
                        let prefix = &p.shown[..p.consumed];
                        let mut choices = preview::candidates(&output, &p.original[p.at..]);
                        choices.retain(|s| s.starts_with(prefix) && s.len() > prefix.len());
                        if !choices.is_empty() {
                            engine.selected = choices
                                .iter()
                                .position(|v| v == &p.shown)
                                .or_else(|| choices.iter().position(|v| v.starts_with(&p.shown)))
                                .unwrap_or(0);
                            p.shown.clone_from(&choices[engine.selected]);
                            engine.options = choices;
                        }
                        result.is_some() || output.len() > 4096
                    } else {
                        !valid
                            || result.is_some()
                            || engine.preview.as_mut().unwrap().extend(&output)
                    };
                    if done && valid && engine.options.len() > 1 {
                        s.message = format!(
                            "补全 {}/{} · Ctrl+[ / Ctrl+] 切换 · Tab 接受",
                            engine.selected + 1,
                            engine.options.len()
                        );
                    }
                    if done {
                        if valid
                            && !matches!(result, Some(Err(_)))
                            && let Some(p) = &engine.preview
                        {
                            engine.cache.remember(
                                &buffer,
                                &model,
                                p,
                                &context,
                                extended,
                                &engine.options,
                            );
                        }
                        engine.stop = None;
                        if !valid
                            || engine
                                .preview
                                .as_ref()
                                .is_none_or(|p| p.remaining().is_empty())
                        {
                            engine.preview = None;
                        }
                        if let Some(Err(e)) = result {
                            s.message = format!("补全失败：{e}");
                        }
                    }
                    cx.notify();
                    !done
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_limit_does_not_stack_with_debounce() {
        assert_eq!(delay(None).as_millis(), 120);
        assert_eq!(delay(Some(Duration::from_millis(50))).as_millis(), 400);
        assert_eq!(delay(Some(Duration::from_secs(1))).as_millis(), 120);
    }
}
