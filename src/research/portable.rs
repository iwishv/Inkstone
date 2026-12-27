use super::engine::{Document, Page};
use super::*;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
};

pub(super) struct View {
    doc: RefCell<Document>,
    pub(super) page: RefCell<Page>,
    pub(super) clipping: Cell<bool>,
    region: Cell<Option<Region>>,
    pub(super) zoom: Cell<f32>,
    origin: Cell<Point<Pixels>>,
    drag: Cell<bool>,
    pub(super) selection: Cell<Option<(usize, usize)>>,
    pub(super) reveal: Cell<bool>,
    scroll: gpui::ScrollHandle,
}

#[derive(Clone, Copy)]
struct Region {
    start: (f32, f32),
    end: (f32, f32),
}
impl Region {
    fn bounds(self, p: &Page) -> (u32, u32, u32, u32) {
        let (x, y) = self.start;
        let (u, v) = self.end;
        let x0 = x.min(u).clamp(0., p.width).floor() as u32;
        let y0 = y.min(v).clamp(0., p.height).floor() as u32;
        let x1 = x.max(u).clamp(0., p.width).ceil() as u32;
        let y1 = y.max(v).clamp(0., p.height).ceil() as u32;
        (x0, y0, x1 - x0, y1 - y0)
    }
}
fn crop(p: &Page, r: Region) -> Result<Vec<u8>, String> {
    if !p.extractable {
        return Err("该 PDF 不允许提取图像".into());
    }
    let (x, y, w, h) = r.bounds(p);
    if w < 4 || h < 4 {
        return Err("请拖选更大的区域".into());
    }
    let pixels = p.image.as_bytes(0).ok_or("页面不可用")?;
    let img = image::RgbaImage::from_fn(w, h, |i, j| {
        let k = (((y + j) * p.width as u32 + x + i) * 4) as usize;
        let a = pixels[k + 3];
        let channel = |v: u8| {
            if a == 0 {
                0
            } else {
                ((v as u32 * 255 / a as u32).min(255)) as u8
            }
        };
        image::Rgba([
            channel(pixels[k + 2]),
            channel(pixels[k + 1]),
            channel(pixels[k]),
            a,
        ])
    });
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}
impl View {
    pub(super) fn toggle_clip(&self) {
        self.clipping.set(!self.clipping.get());
        self.region.set(None);
        self.selection.set(None);
        self.drag.set(false);
    }
    fn coords(&self, pos: Point<Pixels>, scale: f32) -> (f32, f32) {
        let d = pos - self.origin.get();
        (f32::from(d.x) / scale, f32::from(d.y) / scale)
    }
    pub(super) fn excerpt(&self) -> Result<(usize, Vec<u8>), String> {
        let p = self.page.borrow();
        Ok((
            p.number,
            crop(&p, self.region.get().ok_or("请先在 PDF 上拖动框选")?)?,
        ))
    }

    pub(super) fn open(path: &Path, number: usize) -> Result<Self, String> {
        let doc = Document::open(path)?;
        let page = doc.page(number)?;
        Ok(Self {
            doc: RefCell::new(doc),
            page: RefCell::new(page),
            clipping: Cell::new(false),
            region: Cell::new(None),
            zoom: Cell::new(1.),
            origin: Default::default(),
            drag: Cell::new(false),
            selection: Cell::new(None),
            reveal: Cell::new(false),
            scroll: Default::default(),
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
            0 | 1 | 20 => {
                let number = if n == 20 {
                    note.parse().unwrap_or(0)
                } else if n == 0 {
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
                self.scroll.set_offset(point(px(0.), px(0.)));
                self.region.set(None);
                self.selection.set(None);
                self.drag.set(false);
            }
            2 | 3 => self
                .zoom
                .set((self.zoom.get() * if n == 2 { 1.25 } else { 0.8 }).clamp(0.5, 4.)),
            4..=6 | 15 | 16 => {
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
        let scale = (f32::from(w.viewport_size().width) * reader.ratio() - 18.).max(100.) / p.width
            * self.zoom.get();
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
                    if view.clipping.get() {
                        let start = view.coords(e.position, scale);
                        view.region.set(Some(Region { start, end: start }));
                        cx.notify();
                        return;
                    }
                    view.selection
                        .set(view.hit(e.position, scale).map(|i| (i, i)));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                let view = &drag.view;
                if e.dragging()
                    && view.drag.get()
                    && let Some(mut region) = view.region.get()
                {
                    region.end = view.coords(e.position, scale);
                    view.region.set(Some(region));
                    cx.notify();
                    return;
                }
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
        if let Some(r) = self.region.get() {
            let (x, y, width, height) = r.bounds(&p);
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(x as f32 * scale))
                    .top(px(y as f32 * scale))
                    .w(px(width as f32 * scale))
                    .h(px(height as f32 * scale))
                    .border_1()
                    .border_color(ink::accent())
                    .bg(rgba(0x2999e833)),
            );
        }
        if let Some(range) = self.selection.get() {
            if self.reveal.replace(false)
                && let Some(r) = p.lines(range).first()
            {
                self.scroll.set_offset(point(
                    px((16. - r.x * scale).min(0.)),
                    px((32. - r.y * scale).min(0.)),
                ));
            }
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
                        "第 {} / {} 页 · {:.0}% · {}",
                        p.number,
                        self.doc.borrow().len(),
                        self.zoom.get() * 100.,
                        if self.clipping.get() {
                            "拖动框选后，插图或转公式"
                        } else {
                            "拖选文字进行标注"
                        }
                    )),
            )
            .child(
                div()
                    .id(("pdf-page", p.number))
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .bg(ink::sidebar())
                    .child(content),
            )
    }
}

#[cfg(test)]
pub(super) fn check_crop(p: &Page) {
    let r = Region {
        start: (123.2, 56.),
        end: (-1., 6.),
    };
    assert_eq!(r.bounds(p), (0, 6, 124, 50));
    let bytes = crop(p, r).unwrap();
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (124, 50));
    assert!(
        crop(
            p,
            Region {
                start: (0., 0.),
                end: (2., 1.)
            }
        )
        .is_err()
    );
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("note.md");
    let refs = media::attachments(&note, &[bytes]).unwrap();
    assert!(refs[0].starts_with("![](assets/"));
    assert_eq!(
        std::fs::read_dir(dir.path().join("assets"))
            .unwrap()
            .count(),
        1
    );
}
