use super::*;

impl Editor {
    pub(crate) fn preview_block(
        &self,
        b: &Block,
        i: usize,
        base: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut content = div().w_full().min_w_0();
        if b.code && self.blocks.get(i).is_some_and(|orig| std::ptr::eq(orig, b)) {
            return self.code_view(b, i, cx);
        }
        if !b.images.is_empty() {
            content = content.child(self.image_group(b, base, cx));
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
    pub(super) fn list_view(&self, i: usize, cx: &mut Context<Self>) -> Div {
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
}
pub(crate) fn styled(block: &Block, part: Range<usize>, prefs: &settings::Values) -> StyledText {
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
fn measure_columns(text: &str, rows: &[Vec<std::ops::Range<usize>>], cols: usize) -> Vec<f32> {
    let mut widths = vec![70f32; cols];
    for row in rows {
        for (width, r) in widths.iter_mut().zip(row) {
            if *width >= 260. {
                continue;
            }
            let mut size = 28;
            for c in text[r.clone()].chars() {
                size += if c.is_ascii() { 8 } else { 15 };
                if size >= 260 {
                    break;
                }
            }
            *width = width.max(size.min(260) as f32);
        }
    }
    widths
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn table_width_limits() {
    let text = "123456中文中文".repeat(20);
    assert_eq!(
        measure_columns(&text, &[vec![0..6, 6..18, 0..text.len()]], 4),
        vec![76., 88., 260., 70.]
    );
}

pub(super) fn table(
    block: &Block,
    index: usize,
    mut editor: Option<(&Editor, &mut Context<Editor>)>,
    prefs: &settings::Values,
) -> Div {
    use pulldown_cmark::Alignment;
    let cols = block.align.len();
    let measured = block.table_widths.get_or_init(|| {
        use std::{cell::RefCell, rc::Rc};
        if block.rows.len().saturating_mul(cols) >= 1024
            && let Some((_, cx)) = editor.as_mut()
        {
            let initial =
                measure_columns(&block.text, &block.rows[..block.rows.len().min(12)], cols);
            let cache = Rc::new(RefCell::new(initial));
            let target = Rc::downgrade(&cache);
            let text = block.text.clone();
            let rows = block.rows.clone();
            let task = cx
                .background_executor()
                .spawn(async move { measure_columns(&text, &rows, cols) });
            cx.spawn(async move |owner, cx| {
                let widths = task.await;
                // A reparse or tab switch drops the old block.
                if let Some(cache) = target.upgrade()
                    && *cache.borrow() != widths
                {
                    cache.replace(widths);
                    let _ = owner.update(cx, |_, cx| cx.notify());
                }
            })
            .detach();
            cache
        } else {
            Rc::new(RefCell::new(measure_columns(
                &block.text,
                &block.rows,
                cols,
            )))
        }
    });
    let mut widths = measured.borrow().clone();
    if let Some((s, _)) = editor.as_ref() {
        for (i, width) in widths.iter_mut().enumerate() {
            if let Some(w) = s.grid_state.widths.get(&(index, i)) {
                *width = *w;
            }
        }
    }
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
            if block.joined.contains(&p) {
                continue;
            }
            let mut end = i + 1;
            while end < row.len() && block.joined.contains(&(p + end - i)) {
                end += 1;
            }
            let span = end - i;
            let width = widths[i..end].iter().sum::<f32>();
            let grow = (i..end)
                .filter(|col| {
                    !editor
                        .as_ref()
                        .is_some_and(|(s, _)| s.grid_state.widths.contains_key(&(index, *col)))
                })
                .count() as f32;
            let mut cell = div()
                .w(px(width))
                .map(|mut d| {
                    d.style().flex_grow = Some(grow);
                    d
                })
                .flex_shrink_0()
                .when(i > 0, |d| d.border_l_1().border_color(ink::line()))
                .when(block.align[i] == Alignment::Center, |d| d.text_center())
                .when(block.align[i] == Alignment::Right, |d| d.text_right());
            if let Some((s, cx)) = editor.as_mut()
                && block.fields.get(p).is_some_and(|f| f.editable)
            {
                for part in p..p + span {
                    cell = cell.child(s.field_view(index, Some(part), cx));
                }
            } else {
                cell =
                    cell.px_3()
                        .py_2()
                        .child(styled(block, range.start..row[end - 1].end, prefs));
            }
            if let Some((_, cx)) = editor.as_mut() {
                use gpui_component::menu::ContextMenuExt;
                let entity = cx.weak_entity();
                let shape = (block.rows.len(), block.align.len());
                let alignment = block.align[i];

                let measured = std::rc::Rc::new(std::cell::Cell::new(width));
                let actual = measured.clone();
                let handle = |column: bool| {
                    let drag =
                        grid::Handle(cx.entity_id(), index, column, if column { i } else { n });
                    div()
                        .id((if column { "move-col" } else { "move-row" }, p))
                        .absolute()
                        .cursor_grab()
                        .bg(ink::line())
                        .hover(|d| d.bg(ink::accent()))
                        .when(column, |d| d.top_0().left_2().w(px(24.)).h(px(5.)))
                        .when(!column, |d| d.top_2().left_0().h(px(18.)).w(px(5.)))
                        .on_drag(drag, |v, _, _, cx| cx.new(|_| v.clone()))
                };
                let mut host = div()
                    .on_children_prepainted(move |items, _, _| {
                        if let Some(cell) = items.first() {
                            actual.set(f32::from(cell.size.width));
                        }
                    })
                    .id(("table-cell", p))
                    .relative()
                    .drag_over::<grid::Handle>(move |d, drag, _, _| {
                        if drag.1 != index {
                            return d;
                        }
                        let to = if drag.2 { i } else { n };
                        if to == drag.3 {
                            return d;
                        }
                        let d = d.bg(ink::active()).border_color(ink::accent());
                        match (drag.2, to < drag.3) {
                            (true, true) => d.border_l_2(),
                            (true, false) => d.border_r_2(),
                            (false, true) => d.border_t_2(),
                            (false, false) => d.border_b_2(),
                        }
                    })
                    .on_drop(cx.listener(move |s, t: &grid::Handle, w, cx| {
                        s.grid_drag(t, index, n, i, w, cx)
                    }))
                    .w(px(width))
                    .map(|mut d| {
                        d.style().flex_grow = Some(grow);
                        d
                    })
                    .flex_shrink_0()
                    .child(cell.w_full().context_menu(move |m, _, _| {
                        grid::menu(m, entity.clone(), index, n, i, shape, alignment, span)
                    }));
                if span > 1 {
                    line = line.child(host);
                    continue;
                }
                if n == 0 {
                    host = host.child(handle(true));
                }
                if i == 0 {
                    host = host.child(handle(false));
                }
                line = line.child(
                    host.child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .bottom_0()
                            .w(px(5.))
                            .cursor_col_resize()
                            .hover(|d| d.bg(ink::accent()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                    if e.click_count >= 2 {
                                        s.grid_state.widths.remove(&(index, i));
                                        s.grid_state.resizing = None;
                                        cx.stop_propagation();
                                        cx.notify();
                                        return;
                                    }
                                    s.grid_state.resizing =
                                        Some((index, i, e.position.x, measured.get()));
                                    cx.stop_propagation();
                                }),
                            ),
                    ),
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
        .child(crate::live::WholeLines(text))
}
