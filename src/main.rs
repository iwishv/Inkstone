mod agent;
mod bib;
mod document;
mod editing;
mod equation;
mod formulas;
mod grid;
mod history;
mod icons;
mod incremental;
mod ink;
mod latex;
mod library;
mod live;
mod media;
mod navigator;
mod pdf;
mod prediction;
mod reader;
mod recovery;
mod settings;
mod shortcuts;
mod sidebar;
mod smart;
mod tabs;
mod termination;
mod versions;
mod viewport;
mod workspace;
use document::{Block, blocks};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, TitleBar,
    input::{Input, InputEvent, InputState},
};
use std::{ops::Range, path::PathBuf};
use workspace::Tree;

actions!(
    inkstone,
    [
        Save,
        Assistant,
        AskSelection,
        RewriteSelection,
        Open,
        Toggle,
        Finish,
        Folder,
        Sidebar,
        Quit,
        Preferences,
        CloseNote,
        NextField,
        PrevField,
        Find,
        FindFolder,
        QuickOpen,
        Citations,
        ImportDoi,
        Zotero,
        Bibliography,
        NoteLinks,
        SplitRight,
        SplitBelow,
        Detach,
        Graph,
        Versions,
        Replace,
        FindNext,
        FindPrev,
        Bold,
        Italic,
        Link,
        Outline,
        NewTab,
        NextTab,
        PrevTab,
        Recent,
        CompleteMath,
        AcceptGhost,
        AcceptPiece
    ]
);
#[derive(Clone, Copy)]
enum Exit {
    Tab,
    Window,
    App,
}

struct Editor {
    buffer_id: tabs::split::Buffer,
    split: Option<tabs::split::Split>,
    library: library::Panel,
    nav: navigator::Navigator,
    bib: bib::Library,
    reader: Option<std::rc::Rc<reader::Reader>>,
    prediction: prediction::Engine,
    agent: Option<agent::Agent>,
    settings: settings::Settings,
    formulas: formulas::Book,
    media: media::Media,
    tabs: tabs::Tabs,
    tools: editing::Tools,
    newline: &'static str,
    sheet: ScrollHandle,
    layout_cache: viewport::Layout,
    follow: bool,
    history: history::History,
    span: Option<(usize, usize)>,
    math_cache: std::collections::HashMap<(String, bool), Option<latex::Picture>>,
    busy: bool,
    tree: Option<Tree>,
    visible: bool,
    naming: Option<(sidebar::Op, PathBuf, Entity<InputState>)>,
    focus: FocusHandle,
    doc: String,
    blocks: Vec<Block>,
    active: Option<usize>,
    raw: bool,
    path: Option<PathBuf>,
    saved: String,
    entry: Entity<InputState>,
    live: Option<live::Live>,
    message: String,
    dirty: bool,
    pending: bool,
    autosave: recovery::Autosave,
}

impl Editor {
    fn preview_block(&self, b: &Block, i: usize, base: usize, cx: &mut Context<Self>) -> Div {
        let mut content = div().w_full().min_w_0();
        let paired = b.centered && b.images.len() == 2 && b.sizes.iter().all(Option::is_none);
        let mut figures = div()
            .w_full()
            .min_w_0()
            .when(paired, |d| d.flex().items_center().gap_3());
        for (n, url) in b.images.iter().enumerate() {
            let figure = if media::figures::trusted(url) {
                self.remote_figure(url, cx)
            } else if let Some(path) = image_path(self.path.as_deref(), url) {
                self.picture(
                    path,
                    b.sizes.get(n).and_then(Option::as_ref),
                    base,
                    b.source.start,
                    cx,
                )
            } else {
                div().child("仅支持本地图片和 ar5iv 论文插图")
            };
            figures = figures.child(if paired {
                div().min_w_0().flex_1().child(figure)
            } else {
                figure
            });
        }
        if !b.images.is_empty() {
            content = content.child(figures);
        }
        if b.images.is_empty() || !b.text.is_empty() {
            content = content.child(
                if (!b.maths.is_empty() || !b.references.is_empty()) && b.rows.is_empty() {
                    self.math_paragraph(b, i, base, cx)
                } else {
                    paragraph(b, i, &self.settings.values)
                },
            );
        }
        content
    }
    fn list_view(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let b = &self.blocks[i];
        let mut list = div().w_full().min_w_0().flex_shrink_0();
        for (p, f) in b.fields.iter().enumerate() {
            let mark = f.bullet.as_deref().unwrap_or("-");
            let mut line = div()
                .w_full()
                .flex()
                .items_start()
                .pl(px(12. + 20. * f.level.min(8) as f32));
            if let Some(at) = f.task {
                let checked = self.doc.as_bytes()[at] != b' ';
                line = line.child(
                    div()
                        .cursor_pointer()
                        .py_2()
                        .text_color(ink::accent())
                        .child(if checked { "☑" } else { "☐" })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| {
                                s.edit_part(i, Some(p), false, w, cx);
                                if let Some(offset) = s
                                    .active
                                    .and_then(|n| s.blocks[n].fields.get(p))
                                    .and_then(|f| f.task)
                                {
                                    let before = s.snapshot(cx);
                                    s.doc.replace_range(
                                        offset..offset + 1,
                                        if checked { " " } else { "x" },
                                    );
                                    s.history.observe(&before, &s.snapshot(cx));
                                    s.track_changes(s.snapshot(cx) != s.saved, cx);
                                    s.message = if s.dirty {
                                        "尚未保存"
                                    } else {
                                        "没有更改"
                                    }
                                    .into();
                                    cx.notify();
                                }
                            }),
                        ),
                );
            } else {
                line = line.child(div().py_2().text_color(ink::accent()).child(
                    if mark.len() == 1 {
                        "•".to_owned()
                    } else {
                        mark.to_owned()
                    },
                ));
            }
            list = list.child(line.child(div().flex_1().min_w_0().child(self.field_view(
                i,
                Some(p),
                cx,
            ))));
        }
        list
    }
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        let focus = cx.focus_handle();
        window.focus(&focus);
        Self {
            settings,
            library: library::Panel::new(window, cx),
            nav: navigator::Navigator::new(window, cx),
            buffer_id: Default::default(),
            split: None,
            bib: bib::load(),
            reader: None,
            agent: None,
            prediction: Default::default(),
            tabs: Default::default(),
            formulas: Default::default(),
            media: Default::default(),
            tools,
            tree: Tree::restore(),
            newline: "\n",
            sheet: ScrollHandle::new(),
            layout_cache: Default::default(),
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
            message: "点击文字编辑 · ⌘E 切换源码".into(),
        }
    }
    fn input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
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
    fn range(&self) -> Range<usize> {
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
    fn snapshot(&self, cx: &App) -> String {
        let mut text = self.doc.clone();
        if self.active.is_some() {
            if let Some(l) = &self.live {
                text.replace_range(self.range(), l.text());
            } else {
                text.replace_range(self.range(), &self.entry.read(cx).value());
            }
        }
        text
    }
    fn finish(&mut self, cx: &mut Context<Self>) {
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
    fn edit(&mut self, index: usize, raw: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_part(index, None, raw, window, cx);
    }
    fn edit_part(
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
        if !raw && (block.inline.is_some() || !block.images.is_empty() || !block.maths.is_empty()) {
            self.live = Some(live::Live::new(text));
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
    fn toggle(&mut self, _: &Toggle, w: &mut Window, cx: &mut Context<Self>) {
        if self.raw {
            self.finish(cx);
            w.focus(&self.focus);
        } else {
            self.edit(0, true, w, cx)
        }
    }
    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pending {
            self.save_then(None, window, cx);
        }
    }
    fn request_exit(&mut self, exit: Exit, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(exit, Exit::Tab) && self.pdf_dirty() {
            self.message = "PDF 有未保存的批注，请先另存或放弃批注".into();
            window.activate_window();
            cx.notify();
            return;
        }
        if self.pending {
            return;
        }
        if !self.autosave.recovered && self.snapshot(cx) == self.saved {
            self.autosave.clear();
            self.complete_exit(exit, window, cx);
            return;
        }
        self.pending = true;
        window.activate_window();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "要保存对「{}」的更改吗？",
                self.path
                    .as_ref()
                    .map(|p| workspace::label(p))
                    .unwrap_or("未命名笔记".into())
            ),
            Some("选择“不保存”将丢失本次更改。"),
            &[
                PromptButton::ok("保存"),
                PromptButton::cancel("取消"),
                PromptButton::new("不保存"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |editor, cx| {
            let choice = answer.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                s.pending = false;
                match choice {
                    Ok(0) => s.save_then(Some(exit), w, cx),
                    Ok(2) => {
                        s.autosave.clear();
                        s.discard_tab();
                        s.complete_exit(exit, w, cx)
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }
    fn save_then(&mut self, exit: Option<Exit>, window: &mut Window, cx: &mut Context<Self>) {
        let conflict = self
            .path
            .as_ref()
            .is_some_and(|p| std::fs::read_to_string(p).ok().as_ref() != Some(&self.saved));
        if conflict {
            self.message = "文件在外部已改变，请另存为新文件".into();
            cx.notify();
        }
        if let Some(path) = self.path.clone().filter(|_| !conflict) {
            if self.write_note(path, cx) {
                if let Some(exit) = exit {
                    self.complete_exit(exit, window, cx);
                }
            }
            return;
        }
        let dir = self
            .tree
            .as_ref()
            .map(Tree::parent)
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_default();
        self.pending = true;
        let picker = cx.prompt_for_new_path(
            &dir,
            Some(if conflict {
                "更改副本.md"
            } else {
                "未命名.md"
            }),
        );
        cx.spawn_in(window, async move |editor, cx| {
            let result = picker.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                s.pending = false;
                let pending_import = s.media.pending.take();
                match result {
                    Ok(Ok(Some(path))) if !conflict || s.path.as_ref() != Some(&path) => {
                        if s.write_note(path, cx) {
                            if let Some(import) = pending_import {
                                s.import_images(import, w, cx);
                            }
                            if let Some(exit) = exit {
                                s.complete_exit(exit, w, cx);
                            }
                        }
                    }
                    Ok(Ok(_)) => (),
                    _ => {
                        s.message = "无法打开保存窗口".into();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
    fn write_note(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.tabs.contains(&path) {
            self.message = "此文件已在其他标签打开，请另选位置".into();
            cx.notify();
            return false;
        }
        let text = self.snapshot(cx);
        let result = versions::save(&path, &text, None);
        let success = result.is_ok();
        match result {
            Ok(()) => {
                self.autosave.clear();
                self.saved = text;
                self.dirty = false;
                self.tabs.remember(&path);
                self.path = Some(path);
                if let Some(tree) = &mut self.tree {
                    let _ = tree.refresh();
                }
                self.message = "已保存".into()
            }
            Err(e) => self.message = e.to_string(),
        }
        cx.notify();
        success
    }
    fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(false, window, cx)
    }
    fn pick(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Let GPUI release the current event borrow before AppKit changes focus.
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: Some(if folder { "打开目录" } else { "打开" }.into()),
        });
        cx.spawn_in(window, async move |editor, cx| {
            let result = picker.await;
            let _ = editor.update_in(cx, |s, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    for path in paths {
                        if folder {
                            s.open_folder(path, w, cx)
                        } else if reader::is_pdf(&path) {
                            s.open_pdf(path, 1, w, cx);
                        } else if path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("bib"))
                        {
                            s.import_bib(Some(path), None, cx);
                        } else if workspace::note(&path) {
                            s.load(path, w, cx)
                        } else {
                            s.message = "请选择 Markdown、TXT、PDF 或 BibTeX 文件".into();
                            cx.notify();
                        }
                    }
                }
                Ok(Ok(None)) => (),
                _ => {
                    s.message = "无法打开选择窗口".into();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn styled(block: &Block, part: Range<usize>, prefs: &settings::Values) -> StyledText {
    prefs.text(
        block.text[part.clone()].to_owned(),
        block
            .spans
            .iter()
            .filter(|(range, _, _)| range.start >= part.start && range.end <= part.end)
            .map(|(range, b, i)| {
                (
                    range.start - part.start..range.end - part.start,
                    HighlightStyle {
                        font_weight: b.then_some(FontWeight::BOLD),
                        font_style: i.then_some(FontStyle::Italic),
                        ..Default::default()
                    },
                )
            })
            .collect(),
        block.heading > 0,
        block.code,
    )
}
fn table(
    block: &Block,
    index: usize,
    mut editor: Option<(&Editor, &mut Context<Editor>)>,
    prefs: &settings::Values,
) -> Div {
    use pulldown_cmark::Alignment;
    let widths: Vec<_> = (0..block.align.len())
        .map(|i| {
            let max = block
                .rows
                .iter()
                .filter_map(|row| row.get(i))
                .map(|r| {
                    block.text[r.clone()]
                        .chars()
                        .map(|c| if c.is_ascii() { 8 } else { 15 })
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0);
            (max + 28).clamp(70, 260) as f32
        })
        .collect();
    let mut grid = div()
        .w_full()
        .min_w(px(widths.iter().sum::<f32>() + 2.))
        .border_1()
        .border_color(ink::line())
        .rounded_md()
        .overflow_hidden()
        .text_size(px((prefs.size() - 2.).max(12.)))
        .line_height(px(prefs.height(0)));
    for (n, row) in block.rows.iter().enumerate() {
        let mut line = div()
            .flex()
            .w_full()
            .when(n == 0, |d| d.bg(ink::code()).font_weight(FontWeight::BOLD))
            .when(n > 0, |d| d.border_t_1().border_color(ink::line()))
            .when(n > 0 && n % 2 == 0, |d| d.bg(ink::current()));
        for (i, range) in row.iter().enumerate() {
            let p = n * widths.len() + i;
            let mut cell = div()
                .w(px(widths[i]))
                .flex_grow()
                .flex_shrink_0()
                .when(i > 0, |d| d.border_l_1().border_color(ink::line()))
                .when(block.align[i] == Alignment::Center, |d| d.text_center())
                .when(block.align[i] == Alignment::Right, |d| d.text_right());
            if let Some((s, cx)) = editor.as_mut()
                && block.fields.get(p).is_some_and(|f| f.editable)
            {
                cell = cell.child(s.field_view(index, Some(p), cx));
            } else {
                cell = cell
                    .px_3()
                    .py_2()
                    .child(styled(block, range.clone(), prefs));
            }
            if let Some((_, cx)) = editor.as_mut() {
                use gpui_component::menu::ContextMenuExt;
                let entity = cx.weak_entity();
                let shape = (block.rows.len(), block.align.len());
                let alignment = block.align[i];
                line = line.child(
                    div()
                        .id(("table-cell", p))
                        .w(px(widths[i]))
                        .flex_grow()
                        .flex_shrink_0()
                        .child(cell.w_full().context_menu(move |m, _, _| {
                            grid::menu(m, entity.clone(), index, n, i, shape, alignment)
                        })),
                );
            } else {
                line = line.child(cell);
            }
        }
        grid = grid.child(line);
    }
    div().w_full().min_w_0().child(
        div()
            .id(("grid", index))
            .w_full()
            .overflow_x_scroll()
            .child(grid),
    )
}
fn image_path(note: Option<&std::path::Path>, url: &str) -> Option<PathBuf> {
    let url = url.strip_prefix("file://").unwrap_or(url);
    if url.starts_with("//") || url.contains("://") || url.starts_with("data:") {
        return None;
    }
    let path = PathBuf::from(
        percent_encoding::percent_decode_str(url)
            .decode_utf8()
            .ok()?
            .as_ref(),
    );
    if path.is_absolute() {
        Some(path)
    } else {
        Some(note?.parent()?.join(path))
    }
}

#[::core::prelude::v1::test]
fn image_sources() {
    let note = std::path::Path::new("/论文/article.md");
    assert_eq!(
        image_path(Some(note), "fig/图%201.png"),
        Some(PathBuf::from("/论文/fig/图 1.png"))
    );
    assert!(image_path(Some(note), "https://example.org/file.png").is_none());
    assert_eq!(
        image_path(None, "file:///tmp/fig.png"),
        Some(PathBuf::from("/tmp/fig.png"))
    );
}

fn paragraph(block: &Block, index: usize, prefs: &settings::Values) -> Div {
    if let Some(items) = &block.equation {
        return equation::draw(items, index);
    }
    if !block.rows.is_empty() {
        return table(block, index, None, prefs);
    }
    let text = styled(block, 0..block.text.len(), prefs);
    div()
        .w_full()
        .min_h(px(40.))
        .px_3()
        .py_2()
        .rounded_md()
        .when(block.heading > 0, |d| {
            d.font_weight(FontWeight::BOLD)
                .text_size(px(prefs.heading(block.heading)))
                .line_height(px(prefs.height(block.heading)))
        })
        .when(block.code, |d| {
            d.bg(ink::code())
                .font_family(prefs.fonts[2].clone())
                .text_size(px(prefs.size() - 1.))
                .p_4()
        })
        .when(block.centered, |d| d.text_center())
        .when(block.formula, |d| {
            d.text_center().text_size(px(24.)).text_color(ink::accent())
        })
        .child(text)
}
fn button(name: &'static str) -> Stateful<Div> {
    button_base(name).hover(|d| d.bg(ink::hover()))
}
fn button_base(name: &'static str) -> Stateful<Div> {
    div()
        .id(name)
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .cursor_pointer()
        .py_1()
        .px_3()
        .rounded_md()
        .text_sm()
        .text_color(ink::accent())
        .child(name)
}
const TITLE_HEIGHT: f32 = 40.;

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare_layout(window);
        self.schedule_math(cx);
        let visible = self.layout_cache.range.clone();
        let total = if self.raw { 1 } else { self.blocks.len() };
        // Keep the focused input mounted for IME and keyboard events.
        let pinned = self.active.filter(|i| *i < total && !visible.contains(i));
        let leading = match pinned.filter(|i| *i < visible.start) {
            Some(i) => usize::from(i > 0) + 1 + usize::from(i + 1 < visible.start),
            None => usize::from(visible.start > 0),
        };
        let count = visible.len();
        let prefs = &self.settings.values;
        let entity = cx.entity();
        let mut page = div()
            .w_full()
            .min_h_full()
            .bg(prefs.page_color())
            .max_w(px(prefs.width()))
            .flex_shrink_0()
            .p_8()
            .font_family(prefs.fonts[1].clone())
            .text_size(px(prefs.size()))
            .line_height(px(prefs.height(0)))
            .flex()
            .flex_col()
            .gap(px(prefs.spacing()))
            .on_children_prepainted(move |items, w, cx| {
                let items = &items[leading..leading + count];
                entity.update(cx, |s, cx| s.page_layout(items, w, cx));
                #[cfg(feature = "layout-test")]
                if std::env::var_os("INKSTONE_LAYOUT_TEST").is_some() {
                    let width = items[0].size.width;
                    let viewport = w.viewport_size().width;
                    eprintln!(
                        "layout: viewport={viewport:?} content={width:?} rendered={count}/{total}"
                    );
                    let expected = (viewport - px(248.)).min(px(820.)) - px(64.);
                    if (width - expected).abs() > px(2.) {
                        std::process::exit(1);
                    }
                }
            });
        let mut from = 0;
        for i in pinned
            .filter(|i| *i < visible.start)
            .into_iter()
            .chain(visible.clone())
            .chain(pinned.filter(|i| *i >= visible.end))
        {
            if from < i {
                page = page.child(self.layout_cache.spacer(from..i));
            }
            from = i + 1;
            let b = &self.blocks[i];
            let covered = !self.raw
                && b.inline.is_none()
                && self.selected_doc().is_some_and(|r| {
                    let at = self.block_start(i);
                    r.start < at + b.source.len() && r.end > at
                });
            if let Some(hit) = self.search_block(i, cx) {
                page = page.child(hit);
            } else if covered && self.active != Some(i) {
                page = page.child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .bg(ink::selection())
                        .px_3()
                        .py_2()
                        .child(self.doc[b.source.clone()].to_owned())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| s.edit(i, false, w, cx)),
                        ),
                );
            } else if !self.raw && !b.rows.is_empty() {
                page = page.child(table(b, i, Some((self, cx)), prefs));
            } else if !self.raw && !b.fields.is_empty() {
                page = page.child(self.list_view(i, cx));
            } else if !self.raw
                && ((b.inline.is_some() && b.references.is_empty())
                    || self.active == Some(i) && self.live.is_some())
            {
                page = page.child(self.inline_view(i, cx));
            } else if self.active == Some(i) || self.raw {
                page = page.child(
                    div()
                        .font_family(prefs.fonts[2].clone())
                        .child(Input::new(&self.entry)),
                );
            } else {
                let content = self.preview_block(b, i, self.block_start(i), cx);
                page = page.child(
                    div()
                        .id(("paragraph", i))
                        .min_w_0()
                        .w_full()
                        .flex_shrink_0()
                        .cursor_text()
                        .rounded_md()
                        .hover(|d| d.bg(ink::hover()))
                        .child(content)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| s.edit(i, false, w, cx)),
                        ),
                );
            }
        }
        if from < total {
            page = page.child(self.layout_cache.spacer(from..total));
        }
        let title_left = px(if window.is_fullscreen() { 4. } else { 88. });
        let title_width = window.viewport_size().width
            - title_left
            - px(if window.is_fullscreen() { 20. } else { 8. });
        let tool =
            |name, label, selected| icons::tool(name, label, selected, title_width >= px(800.));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_mouse_move(cx.listener(Self::resize_move))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| s.resize_end(w, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.resize_end(w, cx);
                    if let Some(l) = &mut s.live {
                        l.drag = false;
                        cx.notify();
                    }
                }),
            )
            .when(
                self.hint().is_some() && self.focus.is_focused(window),
                |d| {
                    d.key_context("GhostSuggestion")
                        .on_action(
                            cx.listener(|s, _: &AcceptGhost, _, cx| s.accept_hint(false, cx)),
                        )
                        .on_action(cx.listener(|s, _: &AcceptPiece, _, cx| s.accept_hint(true, cx)))
                },
            )
            .when(self.proposing() && self.focus.is_focused(window), |d| {
                d.key_context("MathChoices")
                    .on_action(cx.listener(|s, _: &CompleteMath, _, cx| s.accept_choice(None, cx)))
            })
            .when(
                !self.proposing() && self.live.as_ref().is_some_and(|l| l.part.is_some()),
                |d| {
                    d.key_context("InkstoneField")
                        .on_action(cx.listener(|s, _: &NextField, w, cx| s.tab_field(false, w, cx)))
                        .on_action(cx.listener(|s, _: &PrevField, w, cx| s.tab_field(true, w, cx)))
                },
            )
            .on_key_down(cx.listener(Self::live_key))
            .flex()
            .flex_col()
            .bg(ink::paper())
            .text_color(ink::text())
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(|s, _: &SplitRight, w, cx| s.open_split(None, 0, w, cx)))
            .on_action(cx.listener(|s, _: &SplitBelow, w, cx| s.open_split(None, 1, w, cx)))
            .on_action(cx.listener(|s, _: &Detach, w, cx| s.open_split(None, 2, w, cx)))
            .on_action(
                cx.listener(|s, _: &Graph, w, cx| s.navigate(navigator::Mode::Graph, None, w, cx)),
            )
            .on_action(cx.listener(|s, _: &Citations, w, cx| s.cite(w, cx)))
            .on_action(
                cx.listener(|s, _: &ImportDoi, w, cx| {
                    s.navigate(navigator::Mode::Doi, None, w, cx)
                }),
            )
            .on_action(cx.listener(|s, _: &Zotero, _, cx| s.import_bib(None, None, cx)))
            .on_action(cx.listener(|s, _: &Bibliography, w, cx| s.bibliography(w, cx)))
            .on_action(
                cx.listener(|s, _: &QuickOpen, w, cx| {
                    s.navigate(navigator::Mode::Open, None, w, cx)
                }),
            )
            .on_action(cx.listener(|s, _: &NoteLinks, w, cx| {
                s.navigate(navigator::Mode::Relations, None, w, cx)
            }))
            .on_action(cx.listener(|s, _: &Assistant, w, cx| s.toggle_ai(false, false, w, cx)))
            .on_action(cx.listener(|s, _: &AskSelection, w, cx| s.toggle_ai(true, false, w, cx)))
            .on_action(cx.listener(|s, _: &RewriteSelection, w, cx| s.toggle_ai(true, true, w, cx)))
            .on_action(cx.listener(|s, _: &Preferences, w, cx| s.toggle_settings(w, cx)))
            .on_action(cx.listener(|s, _: &CloseNote, w, cx| s.request_exit(Exit::Tab, w, cx)))
            .on_action(cx.listener(|s, _: &NewTab, w, cx| s.new_tab(w, cx)))
            .on_action(cx.listener(|s, _: &NextTab, w, cx| s.cycle(false, w, cx)))
            .on_action(cx.listener(|s, _: &PrevTab, w, cx| s.cycle(true, w, cx)))
            .on_action(cx.listener(|s, _: &Recent, w, cx| s.show_recent(w, cx)))
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::folder))
            .on_action(cx.listener(Self::sidebar_toggle))
            .on_action(cx.listener(Self::toggle))
            .on_action(cx.listener(|s, _: &Find, w, cx| s.show_search(false, w, cx)))
            .on_action(cx.listener(|s, _: &FindFolder, w, cx| s.show_library(false, w, cx)))
            .on_action(cx.listener(|s, _: &Versions, w, cx| s.show_library(true, w, cx)))
            .on_action(cx.listener(|s, _: &Replace, w, cx| s.show_search(true, w, cx)))
            .on_action(cx.listener(|s, _: &FindNext, _, cx| s.step_match(false, cx)))
            .on_action(cx.listener(|s, _: &FindPrev, _, cx| s.step_match(true, cx)))
            .on_action(cx.listener(|s, _: &Outline, w, cx| s.show_outline(true, w, cx)))
            .on_action(cx.listener(|s, _: &Bold, w, cx| s.format_selection("**", w, cx)))
            .on_action(cx.listener(|s, _: &Italic, w, cx| s.format_selection("*", w, cx)))
            .on_action(cx.listener(|s, _: &Link, w, cx| s.format_selection("[", w, cx)))
            .on_action(cx.listener(|s, _: &Finish, w, cx| {
                if s.nav.mode.is_some() {
                    s.close_nav(w, cx);
                    return;
                }
                if s.library.open {
                    s.close_library(w, cx);
                    return;
                }
                if s.cancel_ai_hint() && s.focus.is_focused(w) {
                    cx.notify();
                    return;
                }
                if s.settings.open {
                    s.toggle_settings(w, cx);
                    return;
                } else if s.ai_open() {
                    s.toggle_ai(false, false, w, cx);
                    return;
                } else if s.cancel_choices() {
                    cx.notify();
                } else if s.tools.open {
                    s.tools.close();
                    cx.notify();
                } else if s.naming.take().is_none() {
                    s.finish(cx);
                } else {
                    cx.notify();
                }
                w.focus(&s.focus);
            }))
            .child(
                TitleBar::new()
                    .h(px(TITLE_HEIGHT))
                    .pl(title_left)
                    .pr_2()
                    .bg(ink::paper())
                    .border_color(ink::line())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .max_w(title_width)
                            .min_w_0()
                            .gap_1()
                            .when(cfg!(feature = "layout-test"), |bar| {
                                bar.on_children_prepainted(|items, w, _| {
                                    if std::env::var_os("INKSTONE_TABS_TEST").is_some() {
                                        let right = items.last().unwrap().right();
                                        assert!(
                                            right <= w.viewport_size().width,
                                            "tools clipped at {right:?}"
                                        );
                                    }
                                })
                            })
                            .child(tool("panel", "目录", self.visible).on_click(
                                cx.listener(|s, _, w, cx| s.sidebar_toggle(&Sidebar, w, cx)),
                            ))
                            .child(self.tab_strip(cx))
                            // Keep a draggable area even when tabs overflow.
                            .child(div().w(px(28.)).h(px(30.)).flex_shrink_0())
                            .child(
                                tool("search", "查找", self.tools.open).on_click(
                                    cx.listener(|s, _, w, cx| s.show_search(false, w, cx)),
                                ),
                            )
                            .child(
                                tool("code", if self.raw { "预览" } else { "源码" }, self.raw)
                                    .on_click(cx.listener(|s, _, w, cx| s.toggle(&Toggle, w, cx))),
                            )
                            .child(
                                tool("folder", "打开", false)
                                    .on_click(cx.listener(|s, _, w, cx| s.open(&Open, w, cx))),
                            )
                            .child(
                                tool("save", "保存", self.dirty)
                                    .on_click(cx.listener(|s, _, w, cx| s.save(&Save, w, cx))),
                            )
                            .child(tool("agent", "AI", self.ai_open()).on_click(
                                cx.listener(|s, _, w, cx| s.toggle_ai(false, false, w, cx)),
                            ))
                            .child(
                                tool("prefs", "设置", self.settings.open)
                                    .on_click(cx.listener(|s, _, w, cx| s.toggle_settings(w, cx))),
                            ),
                    ),
            )
            .when(self.tools.open, |d| d.child(self.search_bar(cx)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(
                        self.visible
                            && (!self.ai_open() || window.viewport_size().width >= px(990.)),
                        |d| d.child(self.sidebar(cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .when(self.split.as_ref().is_some_and(|p| p.below), |d| {
                                d.flex_col()
                            })
                            .child(
                                div()
                                    .id("sheet")
                                    .min_h_0()
                                    .on_drop(cx.listener(|s, t: &tabs::DragTab, w, cx| {
                                        let pos = w.mouse_position();
                                        let below = pos.y > w.viewport_size().height * 0.72;
                                        s.open_split(Some(t.0), usize::from(below), w, cx);
                                    }))
                                    .bg(prefs.margin_color())
                                    .on_drop(cx.listener(Self::drop_images))
                                    .drag_over::<ExternalPaths>(|d, _, _, _| d.bg(ink::active()))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .min_w_0()
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.sheet)
                                    .child(page),
                            )
                            .when_some(self.split.as_ref(), |d, p| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .min_w_0()
                                        .border_1()
                                        .border_color(ink::line())
                                        .child(p.pane.clone()),
                                )
                            }),
                    )
                    .when(self.reader.is_some(), |d| {
                        d.child(self.pdf_panel(window, cx))
                    })
                    .when(self.ai_open(), |d| d.child(self.ai_panel(cx))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .border_t_1()
                    .border_color(ink::line())
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.message.clone()),
                    )
                    .when(self.path.is_some(), |d| {
                        d.child(
                            button("历史")
                                .py_0()
                                .text_xs()
                                .on_click(cx.listener(|s, _, w, cx| s.show_library(true, w, cx))),
                        )
                    })
                    .when(self.path.is_some() && self.tree.is_some(), |d| {
                        d.child(button("链接").py_0().text_xs().on_click(cx.listener(
                            |s, _, w, cx| s.navigate(navigator::Mode::Relations, None, w, cx),
                        )))
                    })
                    .child(self.statistics(cx)),
            )
            .children(self.toolbar(window, cx))
            .children(self.inline_review(cx))
            .when(self.settings.open, |d| d.child(self.preferences_panel(cx)))
            .when(self.library.open, |d| {
                d.child(self.library_panel(window, cx))
            })
            .when(self.nav.mode.is_some(), |d| {
                d.child(self.nav_view(window, cx))
            })
    }
}
fn set_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSString;

    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(bin) = exe.parent() else { return };
    let icon = if bin.ends_with("MacOS") {
        bin.join("../Resources/Inkstone.icns")
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Inkstone.png")
    };
    let path = NSString::from_str(&icon.to_string_lossy());
    if let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &path) {
        let app = NSApplication::sharedApplication(main);
        // Supply a non-null image on AppKit's main thread, independent of Dock's cache.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

fn main() {
    termination::install();
    let app = Application::new().with_assets(icons::Icons);
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_editor(cx);
        }
    });
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| {
            if cx.windows().is_empty() {
                cx.quit()
            } else {
                termination::request()
            }
        });
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-j", Assistant, None),
            KeyBinding::new("cmd-l", AskSelection, None),
            KeyBinding::new("cmd-shift-i", RewriteSelection, None),
            KeyBinding::new("cmd-,", Preferences, None),
            KeyBinding::new("tab", CompleteMath, Some("MathChoices")),
            KeyBinding::new("tab", AcceptGhost, Some("GhostSuggestion")),
            KeyBinding::new("shift-tab", AcceptPiece, Some("GhostSuggestion")),
            KeyBinding::new("tab", NextField, Some("InkstoneField")),
            KeyBinding::new("shift-tab", PrevField, Some("InkstoneField")),
            KeyBinding::new("cmd-w", CloseNote, None),
            KeyBinding::new("cmd-t", NewTab, None),
            KeyBinding::new("ctrl-tab", NextTab, None),
            KeyBinding::new("ctrl-shift-tab", PrevTab, None),
            KeyBinding::new("cmd-shift-r", Recent, None),
            KeyBinding::new("cmd-s", Save, None),
            KeyBinding::new("cmd-o", Open, None),
            KeyBinding::new("cmd-shift-o", Folder, None),
            KeyBinding::new("cmd-shift-b", Sidebar, None),
            KeyBinding::new("cmd-f", Find, None),
            KeyBinding::new("cmd-shift-f", FindFolder, None),
            KeyBinding::new("cmd-p", QuickOpen, None),
            KeyBinding::new("cmd-shift-k", NoteLinks, None),
            KeyBinding::new("cmd-shift-h", Versions, None),
            KeyBinding::new("cmd-alt-f", Replace, None),
            KeyBinding::new("cmd-g", FindNext, None),
            KeyBinding::new("cmd-shift-g", FindPrev, None),
            KeyBinding::new("cmd-shift-l", Outline, None),
            KeyBinding::new("cmd-e", Toggle, None),
            KeyBinding::new("escape", Finish, None),
        ]);
        cx.set_menus(vec![
            Menu {
                name: "墨页".into(),
                items: vec![
                    MenuItem::action("设置…", Preferences),
                    MenuItem::separator(),
                    MenuItem::action("退出墨页", Quit),
                ],
            },
            Menu {
                name: "文件".into(),
                items: vec![
                    MenuItem::action("打开…", Open),
                    MenuItem::action("左右分屏", SplitRight),
                    MenuItem::action("上下分屏", SplitBelow),
                    MenuItem::action("在独立窗口编辑", Detach),
                    MenuItem::action("新建标签", NewTab),
                    MenuItem::action("最近打开", Recent),
                    MenuItem::action("打开目录…", Folder),
                    MenuItem::action("保存", Save),
                    MenuItem::action("版本历史", Versions),
                    MenuItem::separator(),
                    MenuItem::action("上一标签", PrevTab),
                    MenuItem::action("下一标签", NextTab),
                    MenuItem::action("关闭标签", CloseNote),
                ],
            },
            Menu {
                name: "文献".into(),
                items: vec![
                    MenuItem::action("打开 PDF / 导入 BibTeX…", Open),
                    MenuItem::action("通过 DOI 导入…", ImportDoi),
                    MenuItem::action("从本机 Zotero 导入最近 100 条", Zotero),
                    MenuItem::action("插入引用…", Citations),
                    MenuItem::action("生成或更新参考文献", Bibliography),
                ],
            },
            Menu {
                name: "AI".into(),
                items: vec![
                    MenuItem::action("AI 助手", Assistant),
                    MenuItem::action("询问选区", AskSelection),
                    MenuItem::action("改写选区", RewriteSelection),
                ],
            },
            Menu {
                name: "编辑".into(),
                items: vec![
                    MenuItem::action("查找", Find),
                    MenuItem::action("目录搜索与替换", FindFolder),
                    MenuItem::action("快速打开", QuickOpen),
                    MenuItem::action("双向链接", NoteLinks),
                    MenuItem::action("知识关系图谱", Graph),
                    MenuItem::action("查找与替换", Replace),
                    MenuItem::action("下一处", FindNext),
                    MenuItem::action("上一处", FindPrev),
                    MenuItem::separator(),
                    MenuItem::action("加粗", Bold),
                    MenuItem::action("斜体", Italic),
                    MenuItem::action("链接", Link),
                    MenuItem::separator(),
                    MenuItem::action("文档大纲", Outline),
                    MenuItem::action("切换侧栏", Sidebar),
                ],
            },
        ]);
        open_editor(cx);
        set_dock_icon();
    });
}

fn open_editor(cx: &mut App) {
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("墨页".into()),
                traffic_light_position: Some(point(px(15.), px(TITLE_HEIGHT / 2. - 7.))),
                ..TitleBar::title_bar_options()
            }),
            window_min_size: Some(size(px(610.), px(360.))),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(980.), px(750.)),
                cx,
            ))),
            ..Default::default()
        },
        |window, cx| {
            let editor = cx.new(|cx| Editor::new(window, cx));
            editor.update(cx, |s, cx| {
                s.resume_session(window, cx);
                s.offer_recovery(window, cx);
            });
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_RESEARCH_TEST").is_some() {
                tabs::split::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_NAV_TEST").is_some() {
                navigator::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_LIBRARY_TEST").is_some() {
                library::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_AGENT_TEST").is_some() {
                agent::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_VIEWPORT_TEST").is_some() {
                viewport::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_SETTINGS_TEST").is_some() {
                settings::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_FORMULA_TEST").is_some() {
                formulas::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_FIGURE_TEST").is_some() {
                media::figures::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_MEDIA_TEST").is_some() {
                media::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_TABS_TEST").is_some() {
                tabs::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_TOOLS_TEST").is_some() {
                editing::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_CONTINUOUS_TEST").is_some() {
                live::continuous_test(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_BLOCK_TEST").is_some() {
                live::block_test(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("INKSTONE_INLINE_TEST").is_some() {
                live::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if let Some(path) = std::env::var_os("INKSTONE_LAYOUT_TEST") {
                editor.update(cx, |s, cx| {
                    s.load(path.into(), window, cx);
                    s.edit(0, false, window, cx);
                });
                window
                    .to_async(cx)
                    .spawn(async move |cx| {
                        for step in 0..5 {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(900))
                                .await;
                            cx.update(|w, _| match step {
                                0 | 1 => w.zoom_window(),
                                2 => w.resize(size(px(1250.), px(680.))),
                                3 => w.resize(size(px(710.), px(580.))),
                                _ => std::process::exit(0),
                            })
                            .unwrap();
                        }
                    })
                    .detach();
            }
            let weak = editor.downgrade();
            let context = window.to_async(cx);
            let target = weak.clone();
            termination::guard(move || {
                let target = target.clone();
                context
                    .spawn(async move |cx| {
                        let _ = target.update_in(cx, |s, w, cx| s.request_exit(Exit::App, w, cx));
                    })
                    .detach();
            });
            window.on_window_should_close(cx, move |w, cx| {
                if let Some(editor) = weak.upgrade() {
                    if editor.read(cx).pending {
                        return false;
                    }
                    if editor.read(cx).dirty
                        || editor.read(cx).tabs.has_dirty()
                        || editor.read(cx).pdf_dirty()
                    {
                        editor.update(cx, |s, cx| s.request_exit(Exit::Window, w, cx));
                        return false;
                    }
                    editor.update(cx, |s, cx| s.persist(cx));
                }
                termination::clear();
                true
            });
            cx.new(|cx| Root::new(editor, window, cx))
        },
    )
    .unwrap();
    cx.activate(true);
}
