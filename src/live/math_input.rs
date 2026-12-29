use super::view::style;
use super::*;
use regex::Regex;
use std::sync::OnceLock;

// Byte offsets are projected through Markdown so hidden delimiters don't shift colors.
pub(super) fn highlights(
    view: &Projection,
    live: Option<&Live>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(l) = live.filter(|l| l.preview.iter().any(|b| !b.math_sources.is_empty())) else {
        return view
            .runs
            .iter()
            .map(|(r, f)| (r.clone(), style(*f)))
            .collect();
    };
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    let token=TOKEN.get_or_init(||Regex::new(r"\\(?:[a-zA-Z]+|.)|%[^\n]*|[0-9]+(?:\.[0-9]+)?|[a-zA-Z]+|[{}()\[\]]|[_^]|[$]+|[-+=<>*/]").unwrap());
    let mut attrs = vec![(0u16, 0u32); view.text.len()];
    for (r, f) in &view.runs {
        attrs[r.clone()].fill((*f, 0));
    }
    for r in l.preview.iter().flat_map(|b| &b.math_sources) {
        let start = view.visible(r.start);
        let end = view.visible(r.end);
        for m in token.find_iter(&view.text[start..end]) {
            let color = match m.as_str().as_bytes()[0] {
                b'\\' => 0x7542ac,
                b'%' => 0x728679,
                b'0'..=b'9' => 0xb05818,
                b'{' | b'}' | b'(' | b')' | b'[' | b']' => 0x24725c,
                b'_' | b'^' => 0xb23269,
                b'$' => 0x73877d,
                b'a'..=b'z' | b'A'..=b'Z' => 0x205a9e,
                _ => 0x955027,
            };
            let color = if ink::dark() {
                match color {
                    0x7542ac => 0xd7aeff,
                    0xb05818 => 0xffbe89,
                    0xb23269 => 0xff9aca,
                    0x205a9e => 0x9dcbff,
                    0x24725c => 0x92dfc2,
                    0x955027 => 0xf8bf98,
                    _ => 0xa4bbb1,
                }
            } else {
                color
            };
            for a in &mut attrs[start + m.start()..start + m.end()] {
                a.1 = color;
            }
        }
    }
    let mut out = vec![];
    let mut i = 0;
    while i < attrs.len() {
        let (flags, color) = attrs[i];
        let from = i;
        i += 1;
        while i < attrs.len() && attrs[i] == (flags, color) {
            i += 1;
        }
        if flags != 0 || color != 0 {
            let mut s = style(flags);
            if color != 0 {
                s.color = Some(rgb(color).into());
            }
            out.push((from..i, s));
        }
    }
    out
}

const COMMANDS: &str = "frac{}{} dfrac{}{} tfrac{}{} sqrt{} sum_{}^{} prod_{}^{} int_{}^{} iint oint lim_{} infty partial nabla cdot circ times div pm mp leq geq neq approx equiv sim propto subset subseteq supset in notin forall exists emptyset cup cap to rightarrow leftarrow Rightarrow Leftrightarrow mapsto vec{} hat{} bar{} tilde{} dot{} ddot{} overline{} underline{} overbrace{} underbrace{} mathbf{} mathbb{} mathcal{} mathrm{} mathit{} boldsymbol{} bm{} text{} operatorname{} left(\\right) bigl( bigr) sin cos tan log ln exp max min arg det dim alpha beta gamma delta epsilon varepsilon zeta eta theta vartheta iota kappa lambda mu nu xi pi rho sigma tau phi varphi chi psi omega Gamma Delta Theta Lambda Xi Pi Sigma Phi Psi Omega quad qquad ldots cdots vdots ddots begin{} end{} label{} eqref{}";
pub(super) struct Choices {
    block: bool,
    start: usize,
    items: Vec<String>,
    selected: usize,
}
impl Live {
    pub(super) fn choices(&self, book: &formulas::Book) -> Option<Choices> {
        if self.marked.is_some() || !self.selection().is_empty() {
            return None;
        }
        let at = self.cursor();
        if self.part.is_none()
            && !self.cell
            && let Some((start, items)) = super::insert_menu::options(self.text(), at)
        {
            return Some(Choices {
                block: true,
                start,
                items,
                selected: 0,
            });
        }
        let before = &self.text()[..at];
        let slash = before.rfind('\\')?;
        if before[..slash]
            .bytes()
            .rev()
            .take_while(|c| *c == b'\\')
            .count()
            % 2
            == 1
        {
            return None;
        }
        let part = &before[slash + 1..];
        let inside = self
            .preview
            .iter()
            .flat_map(|b| &b.math_sources)
            .any(|r| r.start < slash && at < r.end);
        let (start, items) = if let Some(prefix) = part.strip_prefix("eqref{") {
            if prefix.contains(['}', '{', '\n']) {
                return None;
            }
            (
                slash + 7,
                book.names()
                    .filter(|name| name.starts_with(prefix))
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        } else {
            if part.is_empty()
                || !part.bytes().all(|c| c.is_ascii_alphabetic())
                || (!inside && !"eqref".starts_with(part))
            {
                return None;
            }
            let items = COMMANDS
                .split_whitespace()
                .chain(r"binom{}{} dbinom{}{} overset{}{} underset{}{} mathsf{} mathtt{} mathfrak{} mathscr{} widehat{} widetilde{} textbf{} boxed{} cancel{} phantom{} displaystyle limits substack{} bigcup bigcap bigoplus bigotimes otimes oplus odot ast star perp parallel implies iff subsetneq supseteq setminus coloneqq because therefore pmatrix bmatrix cases aligned".split_whitespace())
                .filter(|cmd| {
                    cmd.starts_with(part) && (inside || cmd.starts_with("eqref")) &&
                        (*cmd != part || matches!(*cmd,"pmatrix"|"bmatrix"|"cases"|"aligned"))
                })
                .take(5)
                .map(|cmd| match cmd {
                    "pmatrix" | "bmatrix" | "cases" | "aligned" => format!("\\begin{{{cmd}}}  \\end{{{cmd}}}"),
                    _ => format!("\\{cmd}"),
                })
                .collect::<Vec<_>>();
            (slash, items)
        };
        (!items.is_empty()).then_some(Choices {
            block: false,
            start,
            items,
            selected: 0,
        })
    }
}
impl Editor {
    fn formula_selection(&self) -> Option<Range<usize>> {
        let l = self.live.as_ref()?;
        if l.marked.is_some()
            || self.span.is_some()
            || self.multi.ranges.len() > 1
            || self.raw
            || self.pending
        {
            return None;
        }
        let sel = l.selection();
        l.preview
            .iter()
            .any(|b| {
                b.math_sources
                    .iter()
                    .zip(&b.maths)
                    .any(|(r, (_, _, display))| {
                        let edge = if *display { 2 } else { 1 };
                        r.start + edge <= sel.start && sel.end + edge <= r.end
                    })
            })
            .then_some(sel)
    }
    pub(crate) fn insert_symbol(&mut self, pattern: &str, w: &mut Window, cx: &mut Context<Self>) {
        let s = self;
        let Some(sel) = s.formula_selection() else {
            return;
        };
        let l = s.live.as_mut().unwrap();
        let (value, pos) = super::palette::snippet(pattern, &l.text()[sel.clone()]);
        l.insert(None, &value, false, None);
        l.place(sel.start + pos, false);
        w.focus(&s.focus);
        s.changed(cx);
    }
    pub(super) fn symbol_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.formula_selection()?;
        let mut bar = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .p_1()
            .rounded_md()
            .bg(ink::code());
        for (i, (label, pattern)) in [
            ("a/b", r"\frac{◇}{◇}"),
            ("√", r"\sqrt{◇}"),
            ("x²", "◇^{◇}"),
            ("xᵢ", "◇_{◇}"),
            ("∑", r"\sum_{◇}^{◇}"),
            ("∫", r"\int_{◇}^{◇}"),
            ("∞", r"\infty "),
            ("π", r"\pi "),
            ("α", r"\alpha "),
            ("β", r"\beta "),
            ("θ", r"\theta "),
            ("×", r"\times "),
            ("±", r"\pm "),
            ("≤", r"\leq "),
            ("≥", r"\geq "),
            ("≠", r"\neq "),
            ("≈", r"\approx "),
            ("→", r"\to "),
            ("∈", r"\in "),
            ("∂", r"\partial "),
            ("[⋯]", r"\begin{bmatrix}◇ & ◇ \\ & \end{bmatrix}"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(
                div()
                    .id(("math-symbol", i))
                    .rounded_md()
                    .px_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(ink::active()))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.insert_symbol(pattern, w, cx);
                        }),
                    ),
            );
        }
        Some(bar)
    }
    pub(crate) fn proposing(&self) -> bool {
        !self.tools.open
            && self.span.is_none()
            && self.live.as_ref().is_some_and(|l| l.choices.is_some())
    }
    pub(crate) fn cancel_choices(&mut self) -> bool {
        self.live.as_mut().and_then(|l| l.choices.take()).is_some()
    }
    pub(crate) fn accept_choice(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let Some(l) = &mut self.live else {
            return;
        };
        let Some(menu) = l.choices.take() else {
            return;
        };
        let Some(value) = menu.items.get(index.unwrap_or(menu.selected)) else {
            return;
        };
        let at = l.cursor();
        if menu.block {
            if let Some((text, pos)) = super::insert_menu::snippet(value, self.newline) {
                l.select(menu.start..at);
                l.insert(None, &text, false, None);
                l.place(menu.start + pos, false);
                self.changed(cx);
            }
            return;
        }
        let mut insert = value.to_owned();
        if !insert.starts_with('\\') && !l.text()[at..].starts_with('}') {
            insert.push('}');
        }
        let p = menu.start
            + insert
                .find("{}")
                .or_else(|| insert.find("  \\end"))
                .map_or(insert.len(), |i| i + 1);
        l.select(menu.start..at);
        l.insert(None, &insert, false, None);
        l.place(p, false);
        self.changed(cx);
    }
    pub(super) fn choice_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.proposing() {
            return false;
        }
        let menu = self.live.as_mut().unwrap().choices.as_mut().unwrap();
        let n = menu.items.len();
        match key {
            "down" => menu.selected = (menu.selected + 1) % n,
            "up" => menu.selected = (menu.selected + n - 1) % n,
            "enter" | "tab" => self.accept_choice(None, cx),
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(super) fn completion_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.proposing() {
            return None;
        }
        let menu = self.live.as_ref()?.choices.as_ref()?;
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .p_1()
            .bg(ink::code())
            .rounded_md()
            .text_sm()
            .line_height(px(24.));
        for (i, value) in menu.items.iter().enumerate() {
            bar = bar.child(
                div()
                    .id(("tex-suggestion", i))
                    .rounded_md()
                    .px_2()
                    .cursor_pointer()
                    .font_family(self.settings.values.fonts[2].clone())
                    .when(i == menu.selected, |d| {
                        d.bg(rgb(0x196954)).text_color(rgb(0xffffff))
                    })
                    .hover(|d| d.bg(rgb(0x307861)).text_color(rgb(0xffffff)))
                    .child(value.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.accept_choice(Some(i), cx);
                        }),
                    ),
            );
        }
        Some(
            bar.child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(if menu.block {
                        "↑↓ 选择 · Enter 插入 · Esc 关闭"
                    } else {
                        "↑↓ 选择 · Tab 补全"
                    }),
            ),
        )
    }
}
