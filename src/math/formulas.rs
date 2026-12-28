use super::*;
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
    time::Duration,
};

type Key = (String, bool);
#[derive(Clone, Copy, PartialEq)]
enum ReferenceKind {
    Equation,
    Caption,
}
#[derive(Default)]
pub(crate) struct Book {
    pub(crate) captions: crate::captions::Index,
    valid: bool,
    indexed: bool,
    by_block: BTreeMap<usize, Vec<(usize, String, bool, bool)>>,
    numbers: BTreeMap<usize, usize>,
    labels: BTreeMap<String, Option<(usize, usize)>>,
    keys: HashMap<usize, Key>,
    previous: HashMap<usize, latex::Picture>,
    wait: Option<Task<()>>,
}

fn tokens() -> &'static Regex {
    static TOKENS: OnceLock<Regex> = OnceLock::new();
    TOKENS
        .get_or_init(|| Regex::new(r"\\(?:\\|%)|%[^\n]*|\\(label|eqref)\s*\{([^{}\s]+)\}").unwrap())
}
// Only a trailing numeric marker on a display equation is a margin number.
// Do not interpret ordinary parentheses or an inline expression as a tag.
fn explicit_number(tex: &str) -> Option<(&str, usize)> {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    let pattern = MARKER.get_or_init(|| {
        Regex::new(concat!(
            r"(?:\\q{1,2}uad\s*)?",
            r"(?:\\text\s*\{\s*\(\s*([0-9]+)\s*\)\s*\}|\\tag\s*\{\s*([0-9]+)\s*\})",
            r"(?:\s*\\label\s*\{[^{}\s]+\})*\s*$"
        ))
        .unwrap()
    });
    let c = pattern.captures(tex)?;
    let start = c.get(0)?.start();
    let body = tex[..start].trim_end();
    if body.is_empty()
        || tex[..start].ends_with('\\')
        || tokens()
            .find_iter(tex)
            .any(|m| m.start() < start && m.end() > start)
    {
        return None;
    }
    Some((body, c.get(1).or_else(|| c.get(2))?.as_str().parse().ok()?))
}

impl Book {
    pub(crate) fn invalidate(&mut self) {
        self.indexed = false;
        self.refresh_visible();
    }
    pub(crate) fn refresh_visible(&mut self) {
        self.valid = false;
    }
    pub(crate) fn names(&self) -> impl Iterator<Item = &String> {
        self.labels
            .iter()
            .filter_map(|(k, v)| v.is_some().then_some(k))
    }
    pub(crate) fn end_edit(&mut self) {
        self.invalidate();
        self.wait = None;
        self.previous.clear();
    }
    fn index_math<'a>(&mut self, offset: usize, block: usize, b: &'a Block, j: usize) -> &'a str {
        let (range, tex, display) = &b.maths[j];
        if !display {
            return tex;
        }
        // Adjacent rows can share the final row's handwritten number.
        // Only suppress an automatic number that would collide with it.
        if explicit_number(tex).is_none()
            && let Some((next, next_tex, true)) = b.maths.get(j + 1)
            && let Some(gap) = b.text.get(range.end..next.start)
            && gap.trim().is_empty()
            && gap.contains('\n')
            && let Some((_, n)) = explicit_number(next_tex)
            && n == self.next_number()
        {
            self.register_labels(tex, n, block);
            return tex;
        }
        self.register(offset, block, tex)
    }
    fn next_number(&self) -> usize {
        self.numbers
            .last_key_value()
            .map_or(1, |(_, n)| n.saturating_add(1))
    }
    fn register<'a>(&mut self, offset: usize, block: usize, tex: &'a str) -> &'a str {
        let (body, n) = explicit_number(tex).unwrap_or_else(|| (tex, self.next_number()));
        self.numbers.insert(offset, n);
        self.register_labels(tex, n, block);
        body
    }
    fn register_labels(&mut self, tex: &str, n: usize, block: usize) {
        if tex.contains(r"\label") {
            for c in tokens().captures_iter(tex) {
                if c.get(1).is_some_and(|m| m.as_str() == "label") {
                    self.labels
                        .entry(c[2].into())
                        .and_modify(|v| *v = None)
                        .or_insert(Some((n, block)));
                }
            }
        }
    }
    pub(crate) fn target(&self, label: &str) -> Option<(usize, usize)> {
        self.labels.get(label).copied().flatten()
    }
    fn resolve(&self, tex: &str) -> String {
        if !tex.contains(r"\label") && !tex.contains(r"\eqref") {
            return tex.to_owned();
        }
        tokens()
            .replace_all(tex, |c: &regex::Captures| {
                match c.get(1).map(|m| m.as_str()) {
                    Some("label") => String::new(),
                    Some("eqref") => self
                        .target(&c[2])
                        .map(|(n, _)| format!("({n})"))
                        .unwrap_or("(??)".into()),
                    _ => c[0].to_owned(),
                }
            })
            .trim()
            .to_owned()
    }
}

impl Editor {
    pub(crate) fn defer_math(&mut self, cx: &mut Context<Self>) {
        self.formulas.wait = Some(cx.spawn(async move |s, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let _ = s.update(cx, |s, cx| {
                s.formulas.wait = None;
                s.formulas.refresh_visible();
                cx.notify();
            });
        }));
    }
    // Source offsets distinguish repeated expressions and remain stable across reflow.
    fn formula_index(&self) -> Vec<(usize, usize, &Block, usize, bool)> {
        let mut items = vec![];
        let edit = self.live.as_ref().map(|l| (self.range(), l));
        for (index, b) in self.blocks.iter().enumerate() {
            for (j, r) in b.math_sources.iter().enumerate() {
                let mut at = r.start;
                if let Some((range, live)) = &edit {
                    if self.active == Some(index) && (live.part.is_none() || range.contains(&at)) {
                        continue;
                    }
                    if at >= range.end && self.active.is_some_and(|i| index >= i) {
                        at = at - range.len() + live.text().len();
                    }
                }
                items.push((at, index, b, j, false));
            }
        }
        if let Some((r, live)) = edit {
            for b in &live.preview {
                for (j, span) in b.math_sources.iter().enumerate() {
                    items.push((r.start + span.start, self.active.unwrap(), b, j, true));
                }
            }
            items.sort_by_key(|v| v.0);
        }
        items
    }
    pub(crate) fn schedule_math(&mut self, cx: &mut Context<Self>) {
        if self.raw || self.formulas.valid {
            return;
        }
        // Labels are global. Scrolling or finishing one background job only
        // needs to revisit the formula entries in the new viewport.
        let mut book = if self.formulas.indexed {
            Book {
                captions: std::mem::take(&mut self.formulas.captions),
                by_block: std::mem::take(&mut self.formulas.by_block),
                numbers: std::mem::take(&mut self.formulas.numbers),
                labels: std::mem::take(&mut self.formulas.labels),
                ..Default::default()
            }
        } else {
            let mut book = Book::default();
            book.captions = crate::captions::Index::new(&self.blocks, &self.doc);
            for (at, index, b, j, editing) in self.formula_index() {
                let display = b.maths[j].2;
                let tex = book.index_math(at, index, b, j);
                book.by_block.entry(index).or_default().push((
                    at,
                    tex.to_owned(),
                    display,
                    editing,
                ));
            }
            book
        };
        book.indexed = true;
        let mut next = None;
        let range = self.layout_cache.range.clone();
        let visible = book
            .by_block
            .range(range.clone())
            .filter(|(i, _)| !self.layout_cache.hidden(**i))
            .flat_map(|(_, group)| group);
        let pinned = self
            .active
            .filter(|i| !range.contains(i))
            .and_then(|i| book.by_block.get(&i));
        for &(at, ref tex, display, editing) in
            visible.chain(pinned.into_iter().flatten().filter(|item| item.3))
        {
            let key = (book.resolve(tex), display);
            if let Some(pic) = self.math_cache.get(&key) {
                if editing && let Some(pic) = pic {
                    book.previous.insert(at, pic.clone());
                }
            } else {
                if editing && let Some(pic) = self.formulas.previous.get(&at) {
                    book.previous.insert(at, pic.clone());
                }
                if !key.0.is_empty()
                    && (!editing || self.formulas.wait.is_none())
                    && (next.is_none() || editing)
                {
                    next = Some(key.clone());
                }
            }
            book.keys.insert(at, key);
        }
        book.wait = self.formulas.wait.take();
        book.valid = true;
        self.formulas = book;
        if self.busy {
            return;
        }
        let Some(key) = next else {
            return;
        };
        if self.math_cache.len() >= 512 {
            let used: HashSet<_> = self.formulas.keys.values().collect();
            self.math_cache.retain(|k, _| used.contains(k));
            if self.math_cache.len() >= 512 {
                return;
            }
        }
        self.busy = true;
        let (tex, display) = key.clone();
        let task = cx
            .background_executor()
            .spawn(async move { latex::render(&tex, display).ok() });
        cx.spawn(async move |s, cx| {
            let result = task.await;
            let _ = s.update(cx, |s, cx| {
                s.busy = false;
                s.formulas.refresh_visible();
                if s.formulas.keys.values().any(|k| k == &key) {
                    if result.is_none() {
                        s.message = "部分公式无法编译，已使用简化显示".into();
                    }
                    use crate::editor::cache::FORMULAS as LIMIT;
                    let incoming = result.as_ref().map_or(0, latex::Picture::bytes);
                    let fits = |s: &Editor| {
                        s.math_cache
                            .values()
                            .flatten()
                            .map(latex::Picture::bytes)
                            .sum::<usize>()
                            + incoming
                            <= LIMIT
                    };
                    if !fits(s) {
                        let used: HashSet<_> = s.formulas.keys.values().collect();
                        s.math_cache.retain(|k, _| used.contains(k));
                    }
                    let pic = if fits(s) {
                        result
                    } else {
                        s.message = "公式缓存已满，部分公式使用简化显示".into();
                        None
                    };
                    s.math_cache.insert(key, pic);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn jump_label(
        &mut self,
        key: &str,
        kind: ReferenceKind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish(cx);
        self.tools.close();
        self.follow = false;
        self.schedule_math(cx);
        if kind == ReferenceKind::Caption {
            if let Some(item) = self.formulas.captions.get(key) {
                self.tools.jump = Some(item.block);
                self.message = format!("{} · {}", item.number, item.title);
            } else {
                self.message = format!("图表标签缺失或重复：{key}");
            }
        } else if let Some((n, index)) = self.formulas.target(key) {
            self.tools.jump = Some(index);
            self.message = format!("公式 ({n}) · {key}");
        } else {
            self.message = if self.formulas.labels.contains_key(key) {
                format!("公式标签重复：{key}")
            } else {
                format!("找不到公式标签：{key}")
            };
        }
        w.focus(&self.focus);
        cx.notify();
    }
    fn reference(&self, key: String, kind: ReferenceKind, cx: &mut Context<Self>) -> Div {
        let target = if kind == ReferenceKind::Caption {
            self.formulas.captions.get(&key).map(|v| v.number.clone())
        } else {
            self.formulas.target(&key).map(|(n, _)| format!("({n})"))
        };
        let name = target.clone().unwrap_or_else(|| format!("(?? · {key})"));
        div()
            .cursor_pointer()
            .text_color(if target.is_some() {
                ink::accent()
            } else {
                ink::danger()
            })
            .underline()
            .child(name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    s.jump_label(&key, kind, w, cx);
                }),
            )
    }
    pub(crate) fn math_paragraph(
        &self,
        b: &Block,
        index: usize,
        base: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut line = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .px_3()
            .py_2()
            .gap_y_1();
        let mut events: Vec<_> = b
            .maths
            .iter()
            .enumerate()
            .map(|(i, (r, _, _))| (r.clone(), Some(i), None))
            .collect();
        events.extend(
            b.references
                .iter()
                .map(|(r, name)| (r.clone(), None, Some(name))),
        );
        events.sort_by_key(|v| v.0.start);
        let mut pos = 0;
        for (range, math, label) in events {
            if range.start < pos || range.end > b.text.len() {
                continue;
            }
            if range.start > pos {
                line = line.child(styled(b, pos..range.start, &self.settings.values));
            }
            pos = range.end;
            if let Some(name) = label {
                let kind = if b.text[range].starts_with(r"\ref{") {
                    ReferenceKind::Caption
                } else {
                    ReferenceKind::Equation
                };
                line = line.child(self.reference(name.clone(), kind, cx));
                continue;
            }
            let i = math.unwrap();
            let (_, tex, display) = &b.maths[i];
            let at = base + (b.math_sources[i].start - b.source.start);
            let key = self.formulas.keys.get(&at);
            let pic = key
                .and_then(|k| self.math_cache.get(k))
                .and_then(Option::as_ref)
                .or_else(|| self.formulas.previous.get(&at));
            let mut view = if let Some(pic) = pic {
                pic.draw(at, *display, self.settings.values.size())
            } else if *display && let Some((body, _)) = explicit_number(tex) {
                // The full-block fallback still contains the source's handwritten number.
                let clean = self.formulas.resolve(body);
                if let Some(items) = document::tex::parse(&clean) {
                    equation::draw(&items, index)
                } else {
                    div().text_color(ink::accent()).child(clean)
                }
            } else if *display
                && let Some(items) = &b.equation
                && !tex.contains(r"\label")
                && !tex.contains(r"\eqref")
            {
                equation::draw(items, index)
            } else {
                let simple = if tex.contains(r"\label") || tex.contains(r"\eqref") {
                    self.formulas.resolve(tex)
                } else {
                    b.text[range].to_owned()
                };
                div().text_color(ink::accent()).child(simple)
            };
            if tex.contains(r"\eqref") {
                let refs = tokens()
                    .captures_iter(tex)
                    .filter(|c| c.get(1).is_some_and(|v| v.as_str() == "eqref"))
                    .map(|c| c[2].to_owned())
                    .collect::<Vec<_>>();
                if refs.len() == 1 && tex.trim() == format!("\\eqref{{{}}}", refs[0]) {
                    let key = refs[0].clone();
                    view = view.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.jump_label(&key, ReferenceKind::Equation, w, cx);
                        }),
                    );
                } else if !refs.is_empty() {
                    view = view.child(
                        div().flex().gap_2().children(
                            refs.into_iter()
                                .map(|k| self.reference(k, ReferenceKind::Equation, cx)),
                        ),
                    );
                }
            }
            if *display && let Some(n) = self.formulas.numbers.get(&at) {
                let duplicate = tokens().captures_iter(tex).any(|c| {
                    c.get(1).is_some_and(|v| v.as_str() == "label")
                        && self.formulas.labels.get(&c[2]) == Some(&None)
                });
                line = line.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().min_w_0().flex_1().text_center().child(view))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_sm()
                                .text_color(if duplicate {
                                    ink::danger()
                                } else {
                                    ink::muted()
                                })
                                .child(if duplicate {
                                    format!("({n}) 标签重复")
                                } else {
                                    format!("({n})")
                                }),
                        ),
                );
            } else if *display {
                line = line.child(div().w_full().flex().justify_center().child(view));
            } else {
                line = line.child(view);
            }
        }
        if pos < b.text.len() {
            line = line.child(styled(b, pos..b.text.len(), &self.settings.values));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::{Book, blocks};

    #[test]
    fn adjacent_equations_share_trailing_number() {
        let doc = "$$a\\tag{7}$$\n\n$$x\\label{density}$$\n$$y\\qquad \\text{(8)}$$\n\n$$z$$";
        let mut book = Book::default();
        let bs = blocks(doc);
        assert_eq!(bs[1].maths.len(), 2);
        for (i, b) in bs.iter().enumerate() {
            for (j, r) in b.math_sources.iter().enumerate() {
                book.index_math(r.start, i, b, j);
            }
        }
        assert_eq!(
            book.numbers.values().copied().collect::<Vec<_>>(),
            [7, 8, 9]
        );
        assert!(!book.numbers.contains_key(&bs[1].math_sources[0].start));
        assert_eq!(book.numbers[&bs[1].math_sources[1].start], 8);
        assert_eq!(book.target("density"), Some((8, 1)));
    }

    #[test]
    fn paper_numbers_are_only_drawn_in_the_margin() {
        let mut book = Book::default();
        let source = r"$$x \qquad \text{(6)}\label{color}$$";
        let b = &blocks(source)[0];
        let body = book.register(0, 0, &b.maths[0].1);
        assert_eq!(book.resolve(body), "x");
        assert_eq!(book.numbers[&0], 6);
        assert_eq!(book.target("color"), Some((6, 0)));
        assert_eq!(book.resolve(r"\eqref{color}"), "(6)");
        assert_eq!(&source[b.source.clone()], source);
        book.register(50, 1, "y");
        assert_eq!(book.numbers[&50], 7);
        assert_eq!(book.register(70, 2, r"z\tag{10}"), "z");
        assert_eq!(book.numbers[&70], 10);
        for expr in [
            r"f(6)",
            r"x\text{(6)}+y",
            r"\text{(6)}",
            r"x_{\text{(6)}}",
            r"x % \text{(6)}",
        ] {
            assert_eq!(super::explicit_number(expr), None);
        }
    }

    #[test]
    fn refs_and_numbering() {
        let input = "参见公式 \\eqref{eq:loss}，另见 \\eqref{eq:b}。\n\n$z$ 和 $$a=2\\label{eq:b}$$\n\n$$\nx^2\\label{eq:loss}\n$$\n\n";
        let b = blocks(input);
        assert_eq!(b[0].references.len(), 2, "{:?}", b[0]);
        assert_eq!(&b[0].text[b[0].references[0].0.clone()], r"\eqref{eq:loss}");
        let mut book = Book::default();
        for (i, item) in b.iter().enumerate() {
            for (source, (_, tex, display)) in item.math_sources.iter().zip(&item.maths) {
                if *display {
                    book.register(source.start, i, tex);
                }
            }
        }
        assert_eq!(book.target("eq:b"), Some((1, 1)));
        assert_eq!(book.target("eq:loss"), Some((2, 2)));
        assert_eq!(
            book.resolve(r"x\eqref{eq:loss}+\eqref{broken}\label{eq:b}"),
            "x(2)+(??)"
        );
        book.register(500, 5, r"\label{eq:loss}");
        assert_eq!(book.target("eq:loss"), None);
        assert_eq!(book.names().count(), 1);
    }
    #[test]
    fn ignore_escaped_and_code() {
        let doc = blocks("\x60\\eqref{a}\x60\n\n~~~tex\n$$a\\label{a}$$ \\eqref{b}\n~~~");
        assert!(
            doc.iter()
                .all(|b| b.references.is_empty() && b.maths.is_empty())
        );
        let mut book = Book::default();
        book.register(
            0,
            0,
            "x % \\label{comment}\n \\\\label{escaped} \\label{有效}",
        );
        assert_eq!(book.names().count(), 1);
        assert_eq!(book.target("有效"), Some((1, 0)));
    }
}

#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let doc = format!(
        "$$x^2\\label{{sq}}$$\n\n{}$$y\\label{{last}}$$\n\n见 \\eqref{{last}}。",
        "正文\n\n".repeat(26)
    );
    editor.update(cx, |s, cx| {
        s.doc = doc.clone();
        s.saved = doc.clone();
        s.blocks = blocks(&doc);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for i in 0..16 {
                cx.background_executor()
                    .timer(Duration::from_millis(320))
                    .await;
                cx.update(|w, cx| {
                    if i == 1 || i == 7 {
                        w.dispatch_keystroke(Keystroke::parse("tab").unwrap(), cx);
                    }
                    if i == 2 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-z").unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!("formula {i} {:?}", s.formulas.labels);
                        match i {
                            0 => {
                                assert_eq!(s.formulas.target("last"), Some((2, 27)));
                                s.replace_text_in_range(None, r"\fra", w, cx);
                                assert!(s.proposing());
                            }
                            1 => {
                                assert!(s.snapshot(cx).starts_with(r"$$\frac{}{}x^2"));
                                assert_eq!(s.live.as_ref().unwrap().cursor(), 8);
                            }
                            2 => assert!(s.snapshot(cx).starts_with(r"$$\fra")),
                            3 => s.splice_doc(0..0, "$$a$$\n\n", w, cx),
                            4 => {
                                assert_eq!(s.formulas.target("last"), Some((3, 28)));
                                s.jump_label("last",ReferenceKind::Equation, w, cx);
                            }
                            5 => assert!(s.sheet.offset().y < px(-150.)),
                            6 => {
                                s.edit(29, false, w, cx);
                                s.replace_text_in_range(None, r"\eqref{la", w, cx);
                                assert!(s.proposing());
                            }
                            7 => assert!(s.snapshot(cx).contains(r"\eqref{last}见")),
                            8 => s.finish(cx),
                            9 => {
                                assert_eq!(s.blocks.last().unwrap().references.len(), 2);
                                let sample =
                                    "$$x\\tag{7}$$\n\n$$a$$\n$$b\\qquad \\text{(8)}$$\n\n$$c$$";
                                s.restore_doc(sample.into(), sample.find("$$a").unwrap(), w, cx);
                            }
                            12=>{
                                let source=format!("见 \\ref{{tab:results}}。\n\n{}<!-- tab:results -->\n| 方法 | 得分 |\n|---|---|\n| A | 42 |\n\n","中间段落\n\n".repeat(60));
                                s.restore_doc(source,0,w,cx);
                                s.finish(cx);
                            }
                            13=>{
                                assert_eq!(s.formulas.captions.get("tab:results").unwrap().number,"表 1");
                                s.splice_doc(0..0,"| 新表 |\n|---|\n| 1 |\n\n",w,cx);
                            }
                            14=>{
                                assert_eq!(s.formulas.captions.get("tab:results").unwrap().number,"表 2");
                                s.jump_label("tab:results",ReferenceKind::Caption,w,cx);
                            }
                            15=>assert!(s.sheet.offset().y<px(-150.)),
                            _ => {
                                assert_eq!(
                                    s.formulas.numbers.values().copied().collect::<Vec<_>>(),
                                    [7, 8, 9]
                                );
                                if i == 10 {
                                    assert!(s.live.is_some());
                                    s.finish(cx);
                                }
                            }
                        }
                    })
                })
                .unwrap();
            }
            std::process::exit(0)
        })
        .detach();
}
