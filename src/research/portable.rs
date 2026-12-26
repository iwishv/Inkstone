use super::engine::{Document, Page};
use super::*;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
};

pub(super) struct View {
    doc: RefCell<Document>,
    page: RefCell<Page>,
    zoom: Cell<f32>,
    origin: Cell<Point<Pixels>>,
    drag: Cell<bool>,
    selection: Cell<Option<(usize, usize)>>,
}

impl View {
    pub(super) fn open(path: &Path, number: usize) -> Result<Self, String> {
        let doc = Document::open(path)?;
        let page = doc.page(number)?;
        Ok(Self {
            doc: RefCell::new(doc),
            page: RefCell::new(page),
            zoom: Cell::new(1.),
            origin: Default::default(),
            drag: Cell::new(false),
            selection: Cell::new(None),
        })
    }
    pub(super) fn selection(&self) -> (usize, String) {
        let p = self.page.borrow();
        (p.number, p.selected(self.selection.get()))
    }
    pub(super) fn action(&self, n: i32, note: &str) -> bool {
        let mut p = self.page.borrow_mut();
        let mut doc = self.doc.borrow_mut();
        match n {
            0 | 1 => {
                let number = if n == 0 {
                    p.number.saturating_sub(1)
                } else {
                    p.number + 1
                };
                if number == 0 || number > doc.len() {
                    return true;
                }
                let Ok(next) = doc.page(number) else {
                    return false;
                };
                *p = next;
                self.selection.set(None);
                self.drag.set(false);
            }
            2 | 3 => self
                .zoom
                .set((self.zoom.get() * if n == 2 { 1.25 } else { 0.8 }).clamp(0.5, 4.)),
            4..=6 => {
                let Some(range) = self.selection.get() else {
                    return false;
                };
                if doc.mark(&p, range, n, note).is_err() {
                    return false;
                }
                self.selection.set(None);
                if let Ok(next) = doc.page(p.number) {
                    *p = next;
                }
            }
            7 => return doc.save(Path::new(note)).is_ok(),
            _ => return false,
        }
        true
    }
    fn hit(&self, pos: Point<Pixels>, scale: f32) -> Option<usize> {
        let offset = pos - self.origin.get();
        self.page
            .borrow()
            .hit(f32::from(offset.x) / scale, f32::from(offset.y) / scale)
    }

    pub(super) fn panel(
        &self,
        w: &Window,
        reader: Rc<super::reader::Reader>,
        cx: &mut Context<Editor>,
    ) -> Div {
        let p = self.page.borrow();
        let scale =
            (f32::from(w.viewport_size().width) * 0.45 - 18.).max(100.) / p.width * self.zoom.get();
        let width = px(p.width * scale);
        let height = px(p.height * scale);

        let origin = reader.clone();
        let down = reader.clone();
        let drag = reader.clone();
        let mut layer = div()
            .w(width)
            .h(height)
            .relative()
            .flex_shrink_0()
            .child(img(p.image.clone()).w(width).h(height))
            .on_children_prepainted(move |items, _, _| {
                if let Some(b) = items.first() {
                    origin.view.origin.set(b.origin);
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    let view = &down.view;
                    view.drag.set(true);
                    view.selection
                        .set(view.hit(e.position, scale).map(|i| (i, i)));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                let view = &drag.view;
                if e.dragging()
                    && view.drag.get()
                    && let Some((start, last)) = view.selection.get()
                    && let Some(i) = view.hit(e.position, scale)
                    && last != i
                {
                    view.selection.set(Some((start, i)));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, move |_, _, _| {
                reader.view.drag.set(false)
            });
        if let Some(range) = self.selection.get() {
            for r in p.lines(range) {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(r.x * scale))
                        .top(px(r.y * scale))
                        .w(px(r.w * scale))
                        .h(px(r.h * scale))
                        .bg(rgba(0x2999e855)),
                );
            }
        }
        let mut content = div().flex().flex_col().gap_2().min_w(width).child(layer);
        for note in &p.notes {
            content = content.child(
                div()
                    .w_full()
                    .p_2()
                    .text_sm()
                    .bg(ink::paper())
                    .text_color(ink::text())
                    .child(format!("批注 · {note}")),
            );
        }
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(ink::muted())
                    .child(format!(
                        "第 {} / {} 页 · {:.0}% · 拖选文字进行标注",
                        p.number,
                        self.doc.borrow().len(),
                        self.zoom.get() * 100.
                    )),
            )
            .child(
                div()
                    .id(("pdf-page", p.number))
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .bg(ink::sidebar())
                    .child(content),
            )
    }
}
