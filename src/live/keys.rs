use super::*;

impl Editor {
    pub(crate) fn travel_edits(
        &mut self,
        forward: bool,
        steps: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.raw || self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        let current = self.snapshot(cx);
        if let Some((doc, at)) =
            self.history
                .travel(forward, steps, &current, &mut self.tools.writing.folds)
        {
            self.restore_doc(doc, at, w, cx);
            self.message = format!("{} {steps} 步", if forward { "已重做" } else { "已撤销" });
        } else {
            self.message = "无可用记录或正文已变化".into();
        }
        cx.notify();
    }
    fn doc_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return false;
        }
        if m.secondary() && key == "z" {
            self.travel_edits(m.shift, 1, w, cx);
            return true;
        }
        if m.secondary() && key == "a" && self.live.as_ref().is_none_or(|l| l.part.is_none()) {
            if self.active.is_none()
                && let Some(i) = self.blocks.iter().position(|b| {
                    b.inline.is_some()
                        || !b.fields.is_empty()
                        || !b.maths.is_empty()
                        || !b.images.is_empty()
                })
            {
                self.edit(i, false, w, cx);
            }
            self.span = Some((0, self.snapshot(cx).len()));
            cx.notify();
            return true;
        }
        let nl = self.newline;
        if let Some(r) = self.selected_doc() {
            match (m.secondary(), key) {
                (true, "c" | "x") => {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.snapshot(cx)[r.clone()].to_owned(),
                    ));
                    if key == "x" {
                        self.splice_doc(r, "", w, cx);
                    }
                }
                (true, "v") => {
                    if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                        let converted = if !m.shift && t.contains('\\') {
                            math_paste::wrap(&t, &self.snapshot(cx), r.clone(), nl)
                        } else {
                            None
                        };
                        self.splice_doc(r, converted.as_deref().unwrap_or(&t), w, cx);
                    }
                }
                (false, "backspace" | "delete") => self.splice_doc(r, "", w, cx),
                (false, "enter") => {
                    self.splice_doc(r, &nl.repeat(if m.shift { 1 } else { 2 }), w, cx)
                }
                (_, "left" | "up" | "right" | "down") => {
                    let back = matches!(key, "left" | "up");
                    let doc = self.snapshot(cx);
                    if m.shift {
                        let (a, b) = self.span.unwrap();
                        let tip = if back {
                            doc[..b]
                                .grapheme_indices(true)
                                .next_back()
                                .map_or(0, |(p, _)| p)
                        } else {
                            b + doc[b..].graphemes(true).next().map_or(0, str::len)
                        };
                        if a == tip {
                            self.restore_doc(doc, a, w, cx);
                        } else {
                            self.span = Some((a, tip));
                            cx.notify();
                        }
                    } else {
                        self.restore_doc(doc, if back { r.start } else { r.end }, w, cx);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if key == "enter"
            && !m.secondary()
            && !m.shift
            && !m.alt
            && !m.control
            && self.live.as_mut().is_some_and(|l| l.enter_code_block(nl))
        {
            self.changed(cx);
            return true;
        }
        let (Some(n), Some(l)) = (self.active, &self.live) else {
            return false;
        };
        if m.secondary() || l.part.is_some() || self.blocks[n].inline.is_none() {
            return false;
        }
        let start = self.range().start;
        let cur = l.state.cursor;
        let sel = l.state.selection();
        if key == "enter"
            && !m.shift
            && l.preview
                .iter()
                .all(|b| b.fields.is_empty() && b.maths.is_empty() && b.images.is_empty())
        {
            self.splice_doc(start + sel.start..start + sel.end, &nl.repeat(2), w, cx);
            return true;
        }
        let back = matches!(key, "left" | "up" | "backspace") && cur == 0;
        let forward = matches!(key, "right" | "down" | "delete") && cur == l.text().len();
        if !back && !forward {
            return false;
        }
        let Some(next) = n
            .checked_add_signed(if back { -1 } else { 1 })
            .filter(|i| self.blocks.get(*i).is_some_and(|b| b.inline.is_some()))
        else {
            return false;
        };
        let other = self.block_start(next)
            + if back {
                self.blocks[next].source.len()
            } else {
                0
            };
        if matches!(key, "backspace" | "delete") && sel.is_empty() {
            let here = start + cur;
            let gap = here.min(other)..here.max(other);
            if self.snapshot(cx)[gap.clone()].trim().is_empty() {
                self.splice_doc(gap, "", w, cx);
                return true;
            }
        } else if m.shift && !matches!(key, "backspace" | "delete") {
            self.span = Some((start + l.state.anchor, other));
            cx.notify();
            return true;
        }
        false
    }
    pub(crate) fn live_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focus.is_focused(w) {
            return;
        }
        // While an IME owns the preedit text, Enter, Tab and arrows select candidates.
        if self.live.as_ref().is_some_and(|l| l.marked.is_some()) || self.tools.open {
            return;
        }
        if self.multi_key(&event.keystroke, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.format_key(&event.keystroke, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if event.keystroke.key == "tab" && !self.proposing() && self.hint().is_some() {
            self.accept_hint(event.keystroke.modifiers.shift, w, cx);
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if !event.keystroke.modifiers.secondary() && self.choice_key(&event.keystroke.key, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let fenced = self
            .live
            .as_ref()
            .is_some_and(|l| l.part.is_none() && crate::ui::code::language(l.text()).is_some());
        if !fenced
            && event.keystroke.modifiers.secondary()
            && event.keystroke.key == "v"
            && !event.keystroke.modifiers.shift
            && (self.paste_rich(w, cx) || (!self.embedded && self.paste_image(w, cx)))
        {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let key = &event.keystroke;
        let smart = !fenced
            && !key.modifiers.secondary()
            && match key.key.as_str() {
                "enter" if !key.modifiers.shift => self.list_key(None, w, cx),
                "tab" if !key.modifiers.control && !key.modifiers.alt => {
                    self.list_key(Some(key.modifiers.shift), w, cx)
                }
                _ => false,
            };
        if smart || self.doc_key(event, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let Some(l) = self.live.as_mut() else { return };
        if l.marked.is_some() {
            return;
        }
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if !m.secondary() && key == "backspace" && l.erase_pair() {
            cx.stop_propagation();
            w.prevent_default();
            self.changed(cx);
            return;
        }
        let i = l.state.cursor;
        let sel = l.state.selection();
        if let (Some(index), Some(p)) = (self.active, l.part) {
            let b = &self.blocks[index];
            let f = &b.fields[p];
            let columns = b.align.len().max(1) as isize;
            let delta = match key {
                "enter" if l.cell => Some(if m.shift { -columns } else { columns }),
                "left" if !m.shift && i == 0 => Some(-1),
                "right" if !m.shift && i == l.text().len() => Some(1),
                "up" if !m.shift && i == 0 => Some(-columns),
                "down" if !m.shift && i == l.text().len() => Some(columns),
                _ => None,
            };
            if let Some(d) = delta {
                if let Some(next) = p
                    .checked_add_signed(d)
                    .filter(|n| b.fields.get(*n).is_some_and(|f| f.editable))
                {
                    self.edit_part(index, Some(next), false, w, cx);
                    if d < 0
                        && let Some(l) = &mut self.live
                    {
                        l.place(l.text().len(), false);
                    }
                } else if key == "enter" && !m.shift && p + columns as usize >= b.fields.len() {
                    let at = b.source.start;
                    let end = b.source.end - f.source.len() + l.text().len();
                    let prefix = self.doc[b.source.clone()].lines().next().unwrap_or("");
                    let indent =
                        &prefix[..prefix.len() - prefix.trim_start_matches(['>', ' ', '\t']).len()];
                    let nl = self.newline;
                    let row = format!("{nl}{indent}|{}", "   |".repeat(columns as usize));
                    self.finish(cx);
                    let before = self.doc.clone();
                    self.doc.insert_str(end, &row);
                    self.history.observe(&before, &self.doc);
                    self.blocks = blocks(&self.doc);
                    if let Some(n) = self
                        .blocks
                        .iter()
                        .position(|b| b.source.start == at && !b.rows.is_empty())
                    {
                        self.edit_part(n, Some(p + columns as usize), false, w, cx);
                    }
                    self.changed(cx);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
            if key == "enter"
                && !m.shift
                && let Some(mark) = f.bullet.as_deref()
            {
                let line = self.doc[..f.source.start].rsplit('\n').next().unwrap_or("");
                let indent = &line[..line.len() - line.trim_start_matches([' ', '\t', '>']).len()];
                let bullet = if mark.len() > 1
                    && let Ok(n) = mark[..mark.len() - 1].parse::<usize>()
                {
                    format!("{}{}", n + 1, &mark[mark.len() - 1..])
                } else {
                    mark.to_owned()
                };
                let nl = self.newline;
                let task = if f.task.is_some() { "[ ] " } else { "" };
                let prefix = format!("{nl}{indent}{bullet} {task}");
                let target = f.source.start + sel.start + prefix.len();
                l.insert(None, &prefix, false, None);
                self.changed(cx);
                self.finish(cx);
                if let Some((idx, k)) = self.blocks.iter().enumerate().find_map(|(n, b)| {
                    b.fields
                        .iter()
                        .position(|f| f.source.start == target)
                        .map(|k| (n, k))
                }) {
                    self.edit_part(idx, Some(k), false, w, cx);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
        }
        // Transfer focus only across adjacent editable text, never skip a table or image.
        if !m.secondary() && !m.shift && sel.is_empty() {
            let back = matches!(key, "left" | "up") && i == 0;
            let forward = matches!(key, "right" | "down") && i == l.text().len();
            if (back || forward)
                && let Some(index) = self.active
                && let Some(other) = index.checked_add_signed(if back { -1 } else { 1 })
                && self.blocks.get(other).is_some_and(|b| b.inline.is_some())
            {
                self.edit(other, false, w, cx);
                if back && let Some(next) = &mut self.live {
                    next.place(next.text().len(), false);
                }
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
        }
        let prev = || {
            l.text()[..i]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(p, _)| p)
        };
        let next = || i + l.text()[i..].graphemes(true).next().map_or(0, str::len);
        match (m.secondary(), key) {
            (true, "a") => {
                l.state.anchor = 0;
                l.state.cursor = l.text().len();
            }
            (true, "c" | "x") => {
                if !sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(l.text()[sel].to_owned()));
                    if key == "x" {
                        l.insert(None, "", false, None);
                    }
                }
            }
            (true, "v") => {
                if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                    let converted = if !fenced
                        && !m.shift
                        && !self.raw
                        && l.part.is_none()
                        && !self.active.is_some_and(|i| self.blocks[i].code)
                    {
                        math_paste::wrap(&t, l.text(), sel, self.newline)
                    } else {
                        None
                    };
                    l.insert(None, converted.as_deref().unwrap_or(&t), false, None);
                }
            }
            (true, "left") | (_, "home") => l.place(0, m.shift),
            (true, "right") | (_, "end") => l.place(l.text().len(), m.shift),
            (false, "left") => l.place(
                if !m.shift && !sel.is_empty() {
                    sel.start
                } else {
                    prev()
                },
                m.shift,
            ),
            (false, "right") => l.place(
                if !m.shift && !sel.is_empty() {
                    sel.end
                } else {
                    next()
                },
                m.shift,
            ),
            (false, "up" | "down") => {
                if let Some(f) = &l.frame {
                    let mut p = f.point(i);
                    p.y += if key == "up" {
                        -f.height / 2.
                    } else {
                        f.height * 1.5
                    };
                    l.place(f.hit(p), m.shift);
                }
            }
            (false, "delete" | "backspace") => {
                if sel.is_empty() {
                    let target = if key == "delete" { next() } else { prev() };
                    l.place(target, true);
                }
                l.insert(None, "", false, None);
            }
            (false, "enter") => {
                let newline = self.newline;
                l.insert(None, newline, false, None)
            }
            _ => return,
        }
        cx.stop_propagation();
        w.prevent_default();
        if matches!(
            key,
            "left" | "right" | "up" | "down" | "home" | "end" | "a" | "c"
        ) {
            // Navigation and copying must not restart the autosave deadline.
            self.prediction_changed(false, cx);
            self.follow = true;
            cx.notify();
        } else {
            self.changed(cx);
        }
    }
}
