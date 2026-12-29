use super::*;

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let s = &self.live.as_ref()?.state;
        let r = s.bytes(r);
        *actual = Some(s.units(r.clone()));
        Some(s.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let s = &self.live.as_ref()?.state;
        Some(UTF16Selection {
            range: s.units(s.selection()),
            reversed: s.cursor < s.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let l = self.live.as_ref()?;
        Some(l.state.units(l.marked.clone()?))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.live {
            l.input_changed |= l.marked.take().is_some();
            self.changed(cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.multi_input(text, None, w, cx) {
            return;
        }
        if let Some(sel) = self.selected_doc() {
            self.splice_doc(sel, text, w, cx);
            return;
        }
        if let Some(l) = &mut self.live {
            if r.is_some() || l.marked.is_some() || !l.pair(text) {
                l.insert(r, text, false, None);
            }
            self.changed(cx);
            if matches!(text, "[" | "/" | "[[" | "@")
                && self
                    .live
                    .as_ref()
                    .is_none_or(|l| crate::ui::code::language(l.text()).is_none())
            {
                self.suggest_nav(w, cx);
            }
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(range) = self.selected_doc() {
            let mut doc = self.snapshot(cx);
            let pos = range.start;
            doc.replace_range(range, "");
            self.restore_doc(doc, pos, w, cx);
        }
        if let Some(l) = &mut self.live {
            l.insert(r, text, true, sel);
            self.changed(cx);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let l = self.live.as_ref()?;
        let Some(f) = &l.frame else {
            return Some(bounds);
        };
        Some(Bounds::new(
            f.point(if l.marked.is_some() {
                l.state.cursor
            } else {
                byte(l.text(), r.start)
            }),
            size(px(1.), f.height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let l = self.live.as_ref()?;
        Some(l.state.utf16(l.frame.as_ref()?.hit(p)))
    }
}
