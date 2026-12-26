use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Writing {
    pub focus: bool,
    pub typewriter: bool,
    pub folds: Folds,
}

pub(crate) type Folds = BTreeMap<usize, String>;

pub(super) fn section_end(blocks: &[Block], i: usize) -> usize {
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
            .pb(px(self.settings.values.spacing()))
            .child(body);
        if self.raw || self.tools.open || self.tools.writing.focus {
            return row.into_any_element();
        }
        let folded = self.tools.writing.folds.contains_key(&i);
        let drag = smart::DragBlock(i, self.buffer_id.clone());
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
                    .on_drag(drag, |info, _, _, cx| cx.new(|_| info.clone())),
            )
            .drag_over::<smart::DragBlock>(move |d, drag, _, _| {
                if drag.0 == i {
                    return d;
                }
                let d = d.border_color(ink::accent());
                if drag.0 < i {
                    d.border_b_2()
                } else {
                    d.border_t_2()
                }
            })
            .on_drop(cx.listener(move |s, b: &smart::DragBlock, w, cx| {
                if s.buffer_id.same(&b.1) {
                    s.move_block(b.0, i, w, cx)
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
