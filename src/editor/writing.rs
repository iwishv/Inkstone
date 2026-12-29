use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Writing {
    pub focus: bool,
    pub reveal: Option<Reveal>,
    pub typewriter: bool,
    pub scroll_tick: Option<std::time::Instant>,
    pub folds: Folds,
}

pub(crate) type Folds = BTreeMap<usize, String>;

pub(crate) fn section_end(blocks: &[Block], i: usize) -> usize {
    let level = blocks[i].heading;
    if level == 0 {
        return i + 1;
    }
    (i + 1..blocks.len())
        .find(|&j| matches!(blocks[j].heading, n if n > 0 && n <= level))
        .unwrap_or(blocks.len())
}

pub(super) fn hidden(blocks: &[Block], folds: &mut Folds, reveal: Option<usize>) -> Vec<bool> {
    if folds.is_empty() {
        return vec![];
    }
    let mut hidden = vec![false; blocks.len()];
    folds.retain(|&i, title| {
        if !blocks
            .get(i)
            .is_some_and(|b| b.heading > 0 && b.text == *title)
        {
            return false;
        }
        let range = i + 1..section_end(blocks, i);
        if range.is_empty() || reveal.is_some_and(|n| range.contains(&n)) {
            return false;
        }
        hidden[range].fill(true);
        true
    });
    hidden
}

impl Editor {
    pub(crate) fn fold(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        let Some(block) = self.blocks.get(i) else {
            return;
        };
        let title = block.text.clone();
        self.finish(cx);
        if !self
            .blocks
            .get(i)
            .is_some_and(|b| b.heading > 0 && b.text == title)
        {
            return;
        }
        let folds = &mut self.tools.writing.folds;
        if folds.remove(&i).is_none() {
            folds.insert(i, title);
        }
        self.layout_cache.invalidate_from(0);
        self.follow = false;
        cx.notify();
    }

    pub(crate) fn block_row(&self, i: usize, body: Div, cx: &mut Context<Self>) -> AnyElement {
        let b = &self.blocks[i];
        let row = div()
            .relative()
            .w_full()
            .flex_shrink_0()
            .pb(px(if self.raw {
                self.settings.values.spacing()
            } else {
                self.settings.values.block_gap(
                    b.heading,
                    self.blocks.get(i + 1).map_or(0, |next| next.heading),
                )
            }))
            .child(self.context_body(i, body, cx));
        if self.raw || self.tools.open || self.tools.writing.focus {
            return row.into_any_element();
        }
        let folded = self.tools.writing.folds.contains_key(&i);
        let source = if self.active == Some(i) {
            self.live.as_ref().map(|l| l.text()).unwrap_or(&b.text)
        } else {
            &b.text
        };
        let preview = source.trim_start().chars().take(56).collect::<String>();
        let drag = smart::DragBlock(
            i,
            self.buffer_id.clone(),
            if preview.is_empty() {
                format!("#{}", i + 1)
            } else {
                preview
            },
            Default::default(),
        );
        let mut row = row
            .id(("block", i))
            .group("block")
            .child(
                div()
                    .id(("drag-block", i))
                    .absolute()
                    .left(-px(31.))
                    .top(px(6.))
                    .w(px(16.))
                    .cursor_pointer()
                    .text_color(ink::muted())
                    .opacity(0.)
                    .group_hover("block", |d| d.opacity(1.))
                    .hover(|d| d.opacity(1.).bg(ink::active()))
                    .child("⠿")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                        if e.modifiers().shift {
                            s.select_blocks_to(i, w, cx);
                        }
                    }))
                    .on_drag(drag, |info, _, _, cx| cx.new(|_| info.clone())),
            )
            .on_drag_move(
                cx.listener(move |_, e: &DragMoveEvent<smart::DragBlock>, _, cx| {
                    if e.bounds.contains(&e.event.position) {
                        let after =
                            e.event.position.y >= e.bounds.top() + e.bounds.size.height * 0.5;
                        let next = Some((i, after));
                        if e.drag(cx).3.replace(next) != next {
                            cx.notify();
                        }
                    }
                }),
            )
            .drag_over::<smart::DragBlock>(move |d, drag, _, _| {
                if drag.0 == i {
                    return d;
                }
                let d = d.border_color(ink::accent());
                if drag.after(i) {
                    d.border_b_2()
                } else {
                    d.border_t_2()
                }
            })
            .on_drop(cx.listener(move |s, b: &smart::DragBlock, w, cx| {
                if s.buffer_id.same(&b.1) {
                    // move_block inserts after a downward target and before an upward target.
                    let target = match (b.0.cmp(&i), b.after(i)) {
                        (std::cmp::Ordering::Less, false) => {
                            (0..i).rev().find(|&j| !s.layout_cache.hidden(j))
                        }
                        (std::cmp::Ordering::Greater, true) => {
                            (i + 1..s.blocks.len()).find(|&j| !s.layout_cache.hidden(j))
                        }
                        _ => Some(i),
                    };
                    if let Some(to) = target {
                        s.move_block(b.0, to, w, cx)
                    }
                }
            }));
        if b.heading > 0
            && i + 1 < self.blocks.len()
            && (self.blocks[i + 1].heading == 0 || self.blocks[i + 1].heading > b.heading)
        {
            row = row.child(
                div()
                    .id(("fold", i))
                    .absolute()
                    .left(-px(14.))
                    .top(px(6.))
                    .cursor_pointer()
                    .text_color(ink::accent())
                    .child(if folded { "▸" } else { "▾" })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _, _, cx| s.fold(i, cx))),
            );
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Folds, blocks, hidden};
    #[test]
    fn nested_folds_reveal_only_ancestors() {
        let b = blocks("# A\n\na\n\n## B\n\nb\n\n# C\n\nc");
        let mut f = Folds::from([(0, "A".into()), (2, "B".into()), (4, "C".into())]);
        assert_eq!(
            hidden(&b, &mut f, None),
            [false, true, true, true, false, true]
        );
        assert_eq!(
            hidden(&b, &mut f, Some(3)),
            [false, false, false, false, false, true]
        );
        assert_eq!(f.len(), 1);
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Reveal {
    Top,
    Bottom,
    Directory,
    Assistant,
}
impl Writing {
    pub(crate) fn edge(
        &mut self,
        pos: Point<Pixels>,
        size: Size<Pixels>,
        left: f32,
        right: f32,
    ) -> bool {
        use Reveal::*;
        let x = f32::from(pos.x);
        let y = f32::from(pos.y);
        let w = f32::from(size.width);
        let h = f32::from(size.height);
        let next = if y <= 10. {
            Some(Top)
        } else if y >= h - 10. {
            Some(Bottom)
        } else if x <= 9. {
            Some(Directory)
        } else if right > 0. && x >= w - 9. {
            Some(Assistant)
        } else {
            self.reveal.filter(|edge| match edge {
                Top => y < TITLE_HEIGHT + if cfg!(target_os = "macos") { 10. } else { 38. },
                Bottom => y > h - 52.,
                Directory => x < left + 10.,
                Assistant => x > w - right - 10.,
            })
        };
        let changed = self.reveal != next;
        self.reveal = next;
        changed
    }
}
impl Editor {
    pub(crate) fn immersive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.tools.writing.focus = !self.tools.writing.focus;
        self.tools.writing.reveal = None;
        self.follow = true;
        if self.live.is_some() || self.active.is_none() {
            w.focus(&self.focus);
        }
        cx.notify();
    }
    pub(crate) fn typewriter(&mut self, cx: &mut Context<Self>) {
        if self.raw {
            self.message = "打字机模式请切换至即时编辑".into();
        } else {
            self.tools.writing.typewriter = !self.tools.writing.typewriter;
            self.smooth = None;
            self.follow = true;
        }
        cx.notify();
    }
}
#[cfg(feature = "layout-test")]
pub(crate) fn writing_smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.restore_doc("测试正文\n\n第二段".into(), 0, w, cx);
        s.immersive(w, cx);
        s.paragraph_focus(cx);
        s.typewriter(cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for (i, key) in ["cmd-=", "cmd--", "cmd-shift-=", "cmd-0", "escape", ""]
                .iter()
                .enumerate()
            {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(440))
                    .await;
                cx.update(|w, cx| {
                    if !key.is_empty() {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!(
                            "writing {i}: {}% {:?}",
                            s.settings.values.zoom,
                            s.sheet.bounds()
                        );
                        assert_eq!(s.settings.values.zoom, [110, 100, 110, 100, 100, 100][i]);
                        assert_eq!(s.snapshot(cx), "测试正文\n\n第二段");
                        assert_eq!(s.tools.writing.focus, i < 4);
                        assert!(s.settings.values.paragraph_focus);
                        if i < 4 {
                            let size = w.viewport_size();
                            assert_eq!(s.sheet.bounds().size, size);
                            let pos = [
                                point(px(130.), px(3.)),
                                point(px(1.), px(160.)),
                                point(px(140.), size.height - px(1.)),
                                point(px(350.), px(240.)),
                            ][i];
                            s.tools.writing.edge(pos, size, 248., 0.);
                            assert_eq!(
                                s.tools.writing.reveal,
                                [
                                    Some(Reveal::Top),
                                    Some(Reveal::Directory),
                                    Some(Reveal::Bottom),
                                    None
                                ][i]
                            );
                            cx.notify();
                        }
                        if i == 5 {
                            assert!(s.sheet.bounds().top() > px(0.));
                        }
                    });
                })
                .unwrap();
            }
            std::process::exit(0);
        })
        .detach();
}
