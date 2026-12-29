use super::*;
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmd {
    Copy,
    Cut,
    Paste,
    Format(&'static str),
    Ask(bool),
    Duplicate,
    Prefix(&'static str),
    Fold,
    Code,
    Language,
    EditMedia(bool),
    Latex,
    Image,
    CropImage,
    ResetImage,
    PairImages,
    Width(u32),
    AlignImage(pulldown_cmark::Alignment),
}
use Cmd::*;

fn options(
    b: &Block,
    source: &str,
    selected: Option<&str>,
    fold: Option<bool>,
    note: Option<&std::path::Path>,
) -> Vec<(&'static str, Cmd)> {
    if let Some(text) = selected {
        let mut v = vec![
            ("复制", Copy),
            ("剪切", Cut),
            ("粘贴替换", Paste),
            ("加粗", Format("**")),
            ("斜体", Format("*")),
            ("删除线", Format("~~")),
        ];
        if !text.contains(['\n', '\r']) {
            v.extend([
                ("行内代码", Format("`")),
                ("插入链接", Format("[")),
                ("行内公式", Format("$")),
            ]);
        }
        v.extend([("询问 AI", Ask(false)), ("让 AI 改写", Ask(true))]);
        return v;
    }
    let mut v = vec![];
    if b.code {
        v.push(("复制代码", Code));
        if super::code::language(source).is_some() {
            v.push(("切换代码语言…", Language));
        }
    }
    if !b.images.is_empty() {
        if b.images.len() == 1 && source.contains("![") {
            v.push(("编辑图片说明", EditMedia(true)));
        }
        v.push((
            if b.images.len() == 1 {
                "复制图片地址"
            } else {
                "复制全部图片地址"
            },
            Image,
        ));
        if b.images.len() == 1
            && let Some(Some(meta)) = b.sizes.first()
        {
            use pulldown_cmark::Alignment::{Center, Left, Right};
            v.extend([
                ("图片左对齐", AlignImage(Left)),
                ("图片居中", AlignImage(Center)),
                ("图片右对齐", AlignImage(Right)),
                ("图片宽度 · 240 px", Width(240)),
                ("图片宽度 · 480 px", Width(480)),
                ("图片宽度 · 720 px", Width(720)),
            ]);
            if media::image_path(note, &b.images[0]).is_some()
                && source
                    .get(meta.marker.end.saturating_sub(b.source.start)..)
                    .is_some_and(|t| t.starts_with(&format!("]({}", b.images[0])))
            {
                v.push(("裁剪图片…", CropImage));
            }
            if meta.width.is_some() {
                v.push(("恢复图片默认尺寸", ResetImage));
            }
        }
    }
    if !b.maths.is_empty() {
        if b.maths.len() == 1 {
            v.push(("编辑公式", EditMedia(false)));
        }
        v.push((
            if b.maths.len() == 1 {
                "复制 LaTeX"
            } else {
                "复制本段全部 LaTeX"
            },
            Latex,
        ));
    }
    if let Some(folded) = fold {
        v.push((
            if folded {
                "展开章节"
            } else {
                "折叠章节"
            },
            Fold,
        ));
    }
    v.extend([("复制 Markdown", Copy), ("在下方创建副本", Duplicate)]);
    if b.inline.is_some()
        && !b.code
        && !b.formula
        && b.images.is_empty()
        && b.fields.is_empty()
        && !source.contains(['\r', '\n'])
        && !source.trim_start().starts_with('<')
    {
        v.extend([
            ("正文", Prefix("")),
            ("一级标题", Prefix("# ")),
            ("二级标题", Prefix("## ")),
            ("三级标题", Prefix("### ")),
            ("引用", Prefix("> ")),
            ("无序列表", Prefix("- ")),
            ("有序列表", Prefix("1. ")),
            ("待办事项", Prefix("- [ ] ")),
        ]);
    }
    v
}

struct Target {
    pair: Option<(Range<usize>, bool)>,
    source: String,
    selected_text: Option<String>,
    caret: Option<usize>,
    id: tabs::split::Buffer,
    index: usize,
    range: Range<usize>,
    selection: Option<Range<usize>>,
}

impl Editor {
    fn menu_target(&self, i: usize, cx: &App) -> Option<Target> {
        if self.pending
            || self.raw
            || self.tools.open
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return None;
        }
        let mut range = self.blocks.get(i)?.source.clone();
        let doc = self.snapshot(cx);
        if let Some(active) = self.active {
            let delta = doc.len() as isize - self.doc.len() as isize;
            if active < i {
                range.start = range.start.checked_add_signed(delta)?;
            }
            if active <= i {
                range.end = range.end.checked_add_signed(delta)?;
            }
        }
        doc.get(range.clone())?;
        let selection = self.selection_range().filter(|r| {
            !r.is_empty()
                && r.start < range.end
                && r.end > range.start
                && doc.get(r.clone()).is_some()
        });
        let pair = (|| {
            if selection.is_some() {
                return None;
            }
            let b = &self.blocks[i];
            let end = match b.images.len() {
                1 if self.blocks.get(i + 1)?.images.len() == 1 => self.blocks[i + 1]
                    .source
                    .end
                    .checked_add_signed(doc.len() as isize - self.doc.len() as isize)
                    .filter(|_| self.active.is_some_and(|active| active <= i + 1))
                    .unwrap_or(self.blocks[i + 1].source.end),
                2 => range.end,
                _ => return None,
            };
            let source = doc.get(range.start..end)?;
            let gap = document::pair::gap(source)?;
            let split = !source[gap.clone()].contains(['\r', '\n']);
            Some((range.start + gap.start..range.start + gap.end, split))
        })();
        Some(Target {
            pair,
            source: doc[range.clone()].to_owned(),
            selected_text: selection.clone().map(|r| doc[r].to_owned()),
            caret: self
                .selection_range()
                .filter(|r| {
                    r.is_empty() && self.active == Some(i) && range.contains(&r.start)
                        || (r.is_empty() && self.active == Some(i) && r.start == range.end)
                })
                .map(|r| r.start),
            id: self.buffer_id.clone(),
            index: i,
            range,
            selection,
        })
    }

    pub(crate) fn context_body(&self, i: usize, body: Div, cx: &mut Context<Self>) -> AnyElement {
        if self.raw || self.tools.open || !self.blocks[i].rows.is_empty() {
            return body.into_any_element();
        }
        let weak = cx.weak_entity();
        div()
            .id(("context-block", i))
            .w_full()
            .min_w_0()
            .child(body.context_menu(move |menu, w, cx| {
                let Some(owner) = weak.upgrade() else {
                    return menu;
                };
                let editor = owner.read(cx);
                if !editor.sheet.bounds().contains(&w.mouse_position())
                    || editor.nav.mode.is_some()
                    || editor.library.open
                {
                    return menu;
                }
                let Some(target) = editor.menu_target(i, cx) else {
                    return menu;
                };
                target.build(menu, editor, weak.clone())
            }))
            .into_any_element()
    }
}
impl Target {
    fn build(self, mut menu: PopupMenu, s: &Editor, weak: WeakEntity<Editor>) -> PopupMenu {
        let target = Rc::new(self);
        let i = target.index;
        let b = &s.blocks[i];
        let src = &target.source;
        let fold = (b.heading > 0
            && s.blocks
                .get(i + 1)
                .is_some_and(|next| next.heading == 0 || next.heading > b.heading))
        .then(|| s.tools.writing.folds.contains_key(&i));
        let mut choices = options(
            b,
            src,
            target.selected_text.as_deref(),
            fold,
            s.path.as_deref(),
        );
        if let Some((_, split)) = &target.pair {
            choices.insert(
                0,
                (
                    if *split {
                        "拆分并排图片"
                    } else {
                        "与下一张图并排"
                    },
                    PairImages,
                ),
            );
        }
        if target.caret.is_some() {
            choices.insert(0, ("在光标处粘贴文本", Paste));
        }
        for (label, cmd) in choices {
            if matches!(cmd, Format("**") | Ask(false) | Prefix("")) {
                menu = menu.separator();
            }
            let t = target.clone();
            let owner = weak.clone();
            menu = menu.item(PopupMenuItem::new(crate::locale::tr(label)).on_click(
                move |_, w, cx| {
                    let _ = owner.update(cx, |s, cx| t.apply(cmd, s, w, cx));
                },
            ));
        }
        menu
    }

    fn apply(&self, cmd: Cmd, s: &mut Editor, w: &mut Window, cx: &mut Context<Editor>) {
        if !self.id.same(&s.buffer_id) {
            return;
        }
        let Some(now) = s.menu_target(self.index, cx) else {
            return;
        };
        if now.pair != self.pair
            || now.source != self.source
            || now.selected_text != self.selected_text
            || now.caret != self.caret
            || now.range != self.range
            || now.selection != self.selection
        {
            s.message = "内容已变化，请重新右键选择".into();
            cx.notify();
            return;
        }
        w.focus(&s.focus);
        let r = self.selection.clone().unwrap_or_else(|| self.range.clone());
        let text = self.selected_text.as_deref().unwrap_or(&self.source);
        let copy = |v: String, cx: &mut Context<Editor>| {
            cx.write_to_clipboard(ClipboardItem::new_string(v))
        };
        match cmd {
            Language => {
                if let Some((range, _)) = super::code::language(text) {
                    s.choose_language(self.index, range, w, cx);
                }
            }
            EditMedia(image) => {
                let selection = if image {
                    text.find("![").and_then(|at| {
                        let start = at + 2;
                        let label = text[start..].split_once("](")?.0;
                        let len = label.split('|').next()?.len();
                        Some(start..start + len)
                    })
                } else {
                    blocks(text)
                        .first()
                        .and_then(|b| b.math_sources.first().cloned())
                        .map(|r| {
                            let raw = &text[r.clone()];
                            let start = r.start + raw.len() - raw.trim_start_matches('$').len();
                            start..start
                        })
                };
                s.edit(self.index, false, w, cx);
                if let (Some(live), Some(range)) = (&mut s.live, selection)
                    && live.text() == text
                    && live.text().get(range.clone()).is_some()
                {
                    live.select(range);
                }
                cx.notify();
            }
            Copy => copy(text.into(), cx),
            Cut => {
                copy(text.into(), cx);
                s.splice_doc(r, "", w, cx);
            }
            Paste => {
                if let Some(t) = cx
                    .read_from_clipboard()
                    .and_then(|v| v.text())
                    .filter(|t| !t.is_empty())
                {
                    if let Some(dest) = self.selection.clone().or_else(|| self.caret.map(|p| p..p))
                    {
                        s.splice_doc(dest, &t, w, cx);
                    }
                }
            }
            Ask(edit) => s.toggle_ai(true, edit, w, cx),
            Format(mark) => s.format_selection(mark, w, cx),
            Fold => s.fold(self.index, cx),
            Prefix(mark) => {
                let p = settings::shortcuts::prefix_range(text);
                s.splice_doc(r.start + p.start..r.start + p.end, mark, w, cx);
            }
            Duplicate => {
                let nl = s.newline;
                let insert = format!("{nl}{nl}{}", text.trim_end_matches(['\r', '\n']));
                let end = r.start + text.trim_end_matches(['\r', '\n']).len();
                s.splice_doc(end..end, &insert, w, cx);
            }
            PairImages => {
                if let Some((gap, split)) = &self.pair {
                    let separator = if *split {
                        s.newline.repeat(2)
                    } else {
                        " ".into()
                    };
                    s.splice_doc(gap.clone(), &separator, w, cx);
                    s.finish(cx);
                    w.focus(&s.focus);
                }
            }
            Code | Image | Latex | CropImage | ResetImage | Width(_) | AlignImage(_) => {
                let parsed = blocks(text);
                let Some(b) = parsed.first() else {
                    return;
                };
                match cmd {
                    Code if b.code => copy(b.text.clone(), cx),
                    Image if !b.images.is_empty() => copy(b.images.join("\n"), cx),
                    Latex if !b.maths.is_empty() => copy(
                        b.maths
                            .iter()
                            .map(|m| m.1.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        cx,
                    ),
                    CropImage => {
                        if let Some(Some(meta)) = b.sizes.first()
                            && let Some(url) = b.images.first()
                        {
                            let start = r.start + meta.marker.end + 2;
                            s.start_crop(url, start..start + url.len(), w, cx);
                        }
                    }
                    ResetImage | Width(_) | AlignImage(_) => {
                        if let Some(Some(meta)) = b.sizes.first()
                            && b.images.len() == 1
                        {
                            let (width, align) = match cmd {
                                Width(n) => (Some(n), meta.align),
                                AlignImage(side) => (meta.width, side),
                                _ => (None, meta.align),
                            };
                            let suffix =
                                document::ImageSize::suffix(width, align, !b.align.is_empty());
                            s.splice_doc(
                                r.start + meta.marker.start..r.start + meta.marker.end,
                                &suffix,
                                w,
                                cx,
                            );
                            s.finish(cx);
                            w.focus(&s.focus);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Cmd::*, blocks, options};
    #[test]
    fn block_specific_commands() {
        for (src, expected) in [
            ("普通段落", Prefix("# ")),
            ("普通段落", Prefix("1. ")),
            ("![标题](a.png)", EditMedia(true)),
            ("$$x^2$$", EditMedia(false)),
            ("~~~rust\nfn f(){}\n~~~", Language),
            ("![图|240](a.png)", ResetImage),
            ("![标题|320:right](assets/original.png)", CropImage),
            ("$$x^2$$", Latex),
            ("~~~rust\nlet a=1;\n~~~", Code),
        ] {
            let b = blocks(src);
            let menu = options(
                &b[0],
                src,
                None,
                None,
                Some(std::path::Path::new("note.md")),
            );
            assert!(
                menu.iter().any(|(_, cmd)| *cmd == expected),
                "{src}: {menu:?}"
            );
            assert!(!menu.iter().any(|(_, cmd)| *cmd == Cut));
        }
    }
    #[test]
    fn selection_has_priority() {
        let b = blocks("# 标题");
        let menu = options(&b[0], "# 标题", Some("甲\n乙"), Some(false), None);
        assert!(menu.contains(&("剪切", Cut)));
        assert!(
            !menu
                .iter()
                .any(|(_, cmd)| matches!(cmd, Fold | Duplicate | Prefix(_) | Format("$")))
        );
    }
}

#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    w.to_async(cx)
        .spawn(async move |cx| {
            for step in 0..12 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(350))
                    .await;
                cx.update(|w, cx| {
                    editor.update(cx, |s, cx| {
                        eprintln!("menu step {step}");
                        match step {
                            0 => s.restore_doc("中文\n\n段落".into(), 0, w, cx),
                            1 => {
                                s.live.as_mut().unwrap().select(0..6);
                                let target = s.menu_target(0, cx).unwrap();
                                assert!(s.menu_target(1, cx).unwrap().selection.is_none());
                                target.apply(Format("**"), s, w, cx);
                                assert_eq!(s.snapshot(cx), "**中文**\n\n段落");
                                target.apply(Cut, s, w, cx);
                                assert_eq!(s.snapshot(cx), "**中文**\n\n段落");
                            }
                            2 => {
                                let target = s.menu_target(1, cx).unwrap();
                                target.apply(Prefix("## "), s, w, cx);
                                assert_eq!(s.snapshot(cx), "**中文**\n\n## 段落");
                            }
                            3 => s.restore_doc("![例图|320](a.png)".into(), 0, w, cx),
                            5 => {
                                s.restore_doc("![甲](a.png)\n\n![乙|240](b.png)".into(), 0, w, cx);
                                s.menu_target(0, cx).unwrap().apply(PairImages, s, w, cx);
                                assert_eq!(s.snapshot(cx), "![甲](a.png) ![乙|240](b.png)");
                                assert!(s.blocks[0].paired);
                            }
                            6 => {
                                s.menu_target(0, cx).unwrap().apply(PairImages, s, w, cx);
                                assert_eq!(s.snapshot(cx), "![甲](a.png)\n\n![乙|240](b.png)");
                                s.travel_edits(false, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "![甲](a.png) ![乙|240](b.png)");
                                s.travel_edits(false, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "![甲](a.png)\n\n![乙|240](b.png)");
                            }
                            7 => {
                                s.restore_doc("$$α$$".into(), 2, w, cx);
                                s.live.as_mut().unwrap().select(2..4);
                                s.insert_symbol(r"\frac{◇}{◇}", w, cx);
                                assert_eq!(s.snapshot(cx), r"$$\frac{α}{}$$");
                            }
                            8 => {
                                s.travel_edits(false, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "$$α$$");
                                s.restore_doc("|A|B|\n|---|---|\n|甲|乙|".into(), 0, w, cx);
                                s.merge_example(w, cx);
                                assert!(s.blocks[0].joined.contains(&3));
                            }
                            9 => {
                                s.travel_edits(false, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "|A|B|\n|---|---|\n|甲|乙|");
                                s.restore_doc("使用Rust".into(), 0, w, cx);
                                s.live.as_mut().unwrap().select(0..6);
                                s.format_selection("#8750bc", w, cx);
                                assert!(s.snapshot(cx).contains("#8750bc"));
                                s.travel_edits(false, 1, w, cx);
                                assert_eq!(s.snapshot(cx), "使用Rust");
                            }
                            10 => s.navigate(navigator::Mode::Proof, None, w, cx),
                            11 => assert_eq!(s.snapshot(cx), "使用Rust"),
                            _ => {
                                s.menu_target(0, cx).unwrap().apply(ResetImage, s, w, cx);
                                assert_eq!(s.snapshot(cx), "![例图](a.png)");
                            }
                        }
                    })
                })
                .unwrap();
            }
            std::process::exit(0);
        })
        .detach();
}
