use super::*;

impl Editor {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let doc = String::from(
            "# 墨页\n\n点击任意段落，编辑 **Markdown** 原文。按 *Esc* 恢复排版。\n\n## 从一个公式开始\n\n$$E=mc^2$$\n\n~~~rust\nfn main() {\n    println!(\"你好，世界！\");\n}\n~~~\n",
        );
        let entry = Self::input(window, cx);
        let tools = editing::Tools::new(window, cx);
        let settings = settings::Settings::new(window, cx);
        cx.observe_window_appearance(window, |s, w, cx| {
            s.settings.apply_theme(w, cx);
            cx.notify();
        })
        .detach();
        let tree = Tree::restore();
        let mut panels = ui::panels::Panels::default();
        if let Some(t) = &tree {
            let _ = panels.switch(t.root.clone());
        }
        let focus = cx.focus_handle();
        window.focus(&focus);
        Self {
            #[cfg(not(target_os = "macos"))]
            menu_bar: gpui_component::menu::AppMenuBar::new(window, cx),
            embedded: false,
            smooth: None,
            multi: Default::default(),
            panels,
            grid_state: Default::default(),
            settings,
            updates: Default::default(),
            library: library::Panel::new(window, cx),
            nav: navigator::Navigator::new(window, cx),
            buffer_id: Default::default(),
            split: None,
            bib: bib::load(),
            reader: None,
            agent: None,
            initial_model: agent::ModelBadge::load(),
            prediction: Default::default(),
            tabs: Default::default(),
            formulas: Default::default(),
            media: Default::default(),
            tools,
            tree,
            newline: "\n",
            sheet: ScrollHandle::new(),
            layout_cache: Default::default(),
            timing: Default::default(),
            follow: false,
            math_cache: Default::default(),
            busy: false,
            visible: true,
            naming: None,
            focus,
            blocks: blocks(&doc),
            saved: doc.clone(),
            doc,
            entry,
            live: None,
            history: Default::default(),
            span: None,
            active: None,
            raw: false,
            path: None,
            dirty: false,
            pending: false,
            autosave: Default::default(),
            message: platform::hint("点击文字编辑 · ⌘E 切换源码"),
        }
    }
    pub(crate) fn input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let entry = cx.new(|cx| InputState::new(window, cx).auto_grow(1, 40));
        cx.subscribe(&entry, |this, field, event: &InputEvent, cx| {
            if field == this.entry && matches!(event, InputEvent::Change) && this.active.is_some() {
                this.track_changes(this.snapshot(cx) != this.saved, cx);
                this.message = if this.dirty {
                    "尚未保存"
                } else {
                    "没有更改"
                }
                .into();
                cx.notify();
            }
        })
        .detach();
        entry
    }
    pub(crate) fn range(&self) -> Range<usize> {
        if self.raw {
            0..self.doc.len()
        } else if let Some(part) = self.live.as_ref().and_then(|l| l.part) {
            self.blocks[self.active.unwrap()].fields[part]
                .source
                .clone()
        } else {
            self.blocks[self.active.unwrap()].source.clone()
        }
    }
    // Split panes observe every update, including scrolling and caret movement.
    // Compare the three slices in place before allocating a new document.
    pub(crate) fn snapshot_if_changed(&self, cx: &App, base: &str) -> Option<String> {
        self.with_text(cx, |prefix, body, suffix| {
            (base
                .strip_prefix(prefix)
                .and_then(|s| s.strip_suffix(suffix))
                != Some(body))
            .then(|| [prefix, body, suffix].concat())
        })
    }
    pub(crate) fn snapshot(&self, cx: &App) -> String {
        self.with_text(cx, |prefix, body, suffix| [prefix, body, suffix].concat())
    }
    pub(crate) fn with_text<T>(&self, cx: &App, f: impl FnOnce(&str, &str, &str) -> T) -> T {
        if self.active.is_none() {
            return f("", &self.doc, "");
        }
        let range = self.range();
        let entry;
        let replacement = if let Some(live) = &self.live {
            live.text()
        } else {
            entry = self.entry.read(cx).value();
            &entry
        };
        f(
            &self.doc[..range.start],
            replacement,
            &self.doc[range.end..],
        )
    }
    pub(crate) fn finish(&mut self, cx: &mut Context<Self>) {
        self.multi = Default::default();
        self.cancel_ai_hint();
        let next = self.snapshot(cx);
        self.history.observe(&self.doc, &next);
        self.update_document(next);
        self.span = None;
        self.live = None;
        self.active = None;
        self.raw = false;
        self.formulas.end_edit();
        cx.notify();
    }
    pub(crate) fn edit(
        &mut self,
        index: usize,
        raw: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_part(index, None, raw, window, cx);
    }
    pub(crate) fn edit_part(
        &mut self,
        index: usize,
        part: Option<usize>,
        raw: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut target = self.blocks[index].source.start;
        self.formulas.invalidate();
        self.tools.close();
        self.span = None;
        if self.active.is_some() {
            let old = self.range();
            if old.end <= target && self.active != Some(index) {
                let len = self
                    .live
                    .as_ref()
                    .map_or_else(|| self.entry.read(cx).value().len(), |l| l.text().len());
                target = target - old.len() + len;
            }
            self.finish(cx);
        }
        self.active = Some(
            self.blocks
                .iter()
                .position(|b| b.source.contains(&target) || b.source.start == target)
                .unwrap_or(0),
        );
        self.raw = raw;
        let block = &self.blocks[self.active.unwrap()];
        let part = if raw {
            None
        } else {
            part.or_else(|| block.fields.iter().position(|f| f.editable))
        };
        if let Some(p) = part {
            if let Some(field) = block.fields.get(p).filter(|f| f.editable) {
                let mut live = live::Live::new(self.doc[field.source.clone()].to_owned());
                live.part = Some(p);
                live.cell = field.bullet.is_none();
                self.live = Some(live);
                window.focus(&self.focus);
                cx.notify();
                return;
            }
            self.active = None;
            cx.notify();
            return;
        }
        let text = self.doc[self.range()].to_owned();
        if !raw
            && (block.inline.is_some()
                || (block.code
                    && crate::ui::code::language(&text).is_some()
                    && text.len() <= 100_000)
                || !block.images.is_empty()
                || !block.maths.is_empty())
        {
            let mut state = live::Live::new(text);
            if block.code {
                let at = state
                    .text()
                    .find('\n')
                    .map_or(state.text().len(), |n| n + 1);
                state.select(at..at);
            }
            self.live = Some(state);
            window.focus(&self.focus);
            cx.notify();
            return;
        }
        self.entry = Self::input(window, cx);
        self.entry.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }
    pub(crate) fn toggle(&mut self, _: &Toggle, w: &mut Window, cx: &mut Context<Self>) {
        if self.raw {
            self.finish(cx);
            w.focus(&self.focus);
        } else {
            self.edit(0, true, w, cx)
        }
    }
}
