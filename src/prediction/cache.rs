use super::{Preview, context};
use crate::{Block, tabs::split::Buffer};
use std::time::Instant;
type Model = (usize, String, String);

#[derive(Default)]
pub(crate) struct Cache(std::collections::VecDeque<Entry>);
struct Entry {
    buffer: Buffer,
    model: Model,
    block: usize,
    extended: bool,
    at: usize,
    input: String,
    choices: Vec<String>,
    time: Instant,
}

impl Cache {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn remember(
        &mut self,
        buffer: &Buffer,
        model: &Model,
        p: &Preview,
        input: &str,
        extended: bool,
        options: &[String],
    ) {
        if p.shown.is_empty() {
            return;
        }
        let choices = if options.is_empty() {
            vec![p.shown.clone()]
        } else {
            options.to_vec()
        };
        self.0.truncate(7);
        self.0.push_front(Entry {
            buffer: buffer.clone(),
            model: model.clone(),
            block: p.block,
            extended,
            at: p.at,
            input: input.into(),
            choices,
            time: Instant::now(),
        });
    }

    // Reuse only the untyped suffix, and only when reconstructing the exact
    // input the model saw (including the opt-in adjacent paragraphs).
    pub(super) fn lookup(
        &mut self,
        buffer: &Buffer,
        model: &Model,
        block: usize,
        text: &str,
        at: usize,
        paper: Option<&[Block]>,
        extended: bool,
    ) -> Option<Vec<String>> {
        self.0.retain(|e| {
            e.time.elapsed().as_secs() < 90
                && e.buffer.same(buffer)
                && &e.model == model
                && e.extended == extended
        });
        for e in &self.0 {
            if e.block != block {
                continue;
            }
            let Some(typed) = text.get(e.at..at) else {
                continue;
            };
            if !e
                .choices
                .iter()
                .any(|s| s.starts_with(typed) && s.len() > typed.len())
            {
                continue;
            }
            let original = if typed.is_empty() {
                std::borrow::Cow::Borrowed(text)
            } else {
                if text.len() > 16384 {
                    continue;
                }
                std::borrow::Cow::Owned(format!("{}{}", &text[..e.at], &text[at..]))
            };
            if context::input(&original, e.at, paper.map(|b| (b, block))) == e.input {
                return Some(
                    e.choices
                        .iter()
                        .filter_map(|s| s.strip_prefix(typed))
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect(),
                );
            }
        }
        None
    }
}

#[test]
fn cached_suffix_requires_same_buffer_and_context() {
    let mut cache = Cache::default();
    let b = Buffer::default();
    let model = (1, "model".into(), String::new());
    let p = Preview {
        block: 0,
        original: "甲。".into(),
        at: 3,
        shown: "乙丙".into(),
        consumed: 0,
    };
    cache.remember(&b, &model, &p, &context::input("甲。", 3, None), false, &[]);
    assert_eq!(
        cache
            .lookup(&b, &model, 0, "甲乙。", 6, None, false)
            .unwrap(),
        ["丙"]
    );
    assert!(
        cache
            .lookup(&b, &model, 0, "甲乙！", 6, None, false)
            .is_none()
    );
    let mut p = p;
    p.shown = "🌱e\u{301}丙".into();
    cache.remember(&b, &model, &p, &context::input("甲。", 3, None), false, &[]);
    let entered = "甲🌱e\u{301}";
    assert_eq!(
        cache
            .lookup(
                &b,
                &model,
                0,
                &format!("{entered}。"),
                entered.len(),
                None,
                false
            )
            .unwrap(),
        ["丙"]
    );
    assert!(
        cache
            .lookup(&b, &model, 0, "甲\n乙。", 7, None, false)
            .is_none()
    );
    assert!(
        cache
            .lookup(&Buffer::default(), &model, 0, "甲。", 3, None, false)
            .is_none()
    );
}
