use super::*;
use std::sync::Arc;
pub(super) struct Crop {
    note: PathBuf,
    buffer: tabs::split::Buffer,
    before: String,
    target: Range<usize>,
    bytes: Arc<Vec<u8>>,
    dimensions: (u32, u32),
    start: [f32; 2],
    end: [f32; 2],
    busy: bool,
    dragging: bool,
}
fn crop_copy(note: &Path, bytes: &[u8], rect: [f32; 4]) -> io::Result<tempfile::NamedTempFile> {
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(io::Error::other)?;
    let (w, h) = (decoded.width(), decoded.height());
    let [x, y, right, bottom] = rect;
    let x = (x * w as f32).floor() as u32;
    let y = (y * h as f32).floor() as u32;
    let right = ((right * w as f32).ceil() as u32).min(w);
    let bottom = ((bottom * h as f32).ceil() as u32).min(h);
    if x >= right || y >= bottom {
        return Err(io::Error::other("请重新框选区域"));
    }
    let mut out = io::Cursor::new(Vec::new());
    decoded
        .crop_imm(x, y, right - x, bottom - y)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(io::Error::other)?;
    Ok(stage_images(note, &[out.into_inner()])?.remove(0))
}
impl Editor {
    pub(crate) fn start_crop(
        &mut self,
        url: &str,
        target: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(note) = self.path.clone() else {
            self.message = "请先保存笔记".into();
            cx.notify();
            return;
        };
        let Some(path) = image_path(Some(&note), url) else {
            return;
        };
        let before = self.snapshot(cx);
        if before.get(target.clone()) != Some(url) || self.pending {
            return;
        }
        let buffer = self.buffer_id.clone();
        let win = w.window_handle();
        let job = cx.background_executor().spawn(async move {
            let bytes = read_files(std::slice::from_ref(&path))?.remove(0);
            let dimensions = image::ImageReader::new(io::Cursor::new(&bytes))
                .with_guessed_format()?
                .into_dimensions()
                .map_err(io::Error::other)?;
            Ok::<_, io::Error>((path, bytes, dimensions))
        });
        self.message = "正在准备裁剪…".into();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let loaded = job.await;
            let _ = win.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.pending
                        || s.media.preview.is_some()
                        || !s.buffer_id.same(&buffer)
                        || s.path.as_ref() != Some(&note)
                        || s.snapshot(cx) != before
                    {
                        return;
                    }
                    let Ok((path, bytes, dimensions)) = loaded else {
                        s.message = "无法读取本地图片".into();
                        cx.notify();
                        return;
                    };
                    s.message.clear();
                    s.enlarge(path.into(), w, cx);
                    if s.media.preview.is_some() {
                        s.media.crop = Some(Crop {
                            note,
                            buffer,
                            before,
                            target,
                            bytes: Arc::new(bytes),
                            dimensions,
                            start: [0.1, 0.1],
                            end: [0.9, 0.9],
                            busy: false,
                            dragging: false,
                        });
                    }
                });
            });
        })
        .detach();
    }
    pub(super) fn save_crop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.media.crop.as_mut() else {
            return;
        };
        if c.busy {
            return;
        }
        c.busy = true;
        let [x, y] = c.start;
        let [u, v] = c.end;
        let rect = [x.min(u), y.min(v), x.max(u), y.max(v)];
        let note = c.note.clone();
        let token = c.bytes.clone();
        let bytes = token.clone();
        let job = cx
            .background_executor()
            .spawn(async move { crop_copy(&note, &bytes, rect) });
        let win = w.window_handle();
        cx.spawn(async move |owner, cx| {
            let result = job.await;
            let _ = win.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if !s
                        .media
                        .crop
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(&token, &c.bytes))
                    {
                        return;
                    }
                    let c = s.media.crop.take().unwrap();
                    s.dismiss_picture(w, cx);
                    match result {
                        Ok(file)
                            if !s.pending
                                && s.buffer_id.same(&c.buffer)
                                && s.path.as_ref() == Some(&c.note)
                                && s.snapshot(cx) == c.before
                                && s.live.as_ref().is_none_or(|l| l.marked.is_none()) =>
                        {
                            let Ok((_, path)) = file.keep() else {
                                s.message = "保存附件失败".into();
                                cx.notify();
                                return;
                            };
                            let link = format!("assets/{}", workspace::label(&path));
                            s.splice_doc(c.target, &link, w, cx);
                            s.finish(cx);
                            s.follow = false;
                            s.message = "已裁剪为新附件，原图保留".into();
                        }
                        Ok(_) => s.message = "文档已变化，未替换图片".into(),
                        Err(e) => s.message = format!("裁剪失败：{e}"),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn crop_view(
        &self,
        window: &Window,
        source: ImageSource,
        focus: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Div {
        let c = self.media.crop.as_ref().unwrap();
        let (iw, ih) = c.dimensions;
        let size = window.viewport_size();
        let scale = ((f32::from(size.width) - 64.) / iw as f32)
            .min((f32::from(size.height) - 170.) / ih as f32)
            .max(0.001);
        let (width, height) = (iw as f32 * scale, ih as f32 * scale);
        let origin = Rc::new(Cell::new(point(px(0.), px(0.))));
        let bounds = origin.clone();
        let position = move |p: Point<Pixels>| {
            let d = p - origin.get();
            [
                (f32::from(d.x) / width).clamp(0., 1.),
                (f32::from(d.y) / height).clamp(0., 1.),
            ]
        };
        let down = position.clone();
        let [x, y] = c.start;
        let [u, v] = c.end;
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x071311fa))
            .track_focus(focus)
            .flex()
            .flex_col()
            .gap_3()
            .items_center()
            .justify_center()
            .on_action(cx.listener(|s, _: &Finish, w, cx| {
                cx.stop_propagation();
                s.dismiss_picture(w, cx);
            }))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0xffffff))
                    .child(crate::locale::tr("在图上拖动框选 · 保存为新图片，保留原图")),
            )
            .child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .on_children_prepainted(move |items, _, _| {
                        if let Some(b) = items.first() {
                            bounds.set(b.origin);
                        }
                    })
                    .child(img(source).size_full())
                    .child(
                        div()
                            .absolute()
                            .left(px(width * x.min(u)))
                            .top(px(height * y.min(v)))
                            .w(px(width * (x - u).abs()))
                            .h(px(height * (y - v).abs()))
                            .border_2()
                            .border_color(rgb(0xffffff))
                            .bg(rgba(0x50d9ad30)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(c) = s.media.crop.as_mut().filter(|c| !c.busy) {
                                c.dragging = true;
                                c.start = down(e.position);
                                c.end = c.start;
                                cx.notify();
                            }
                        }),
                    ),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| {
                    if let Some(c) = s.media.crop.as_mut() {
                        c.dragging = false;
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && let Some(c) = s.media.crop.as_mut().filter(|c| !c.busy && c.dragging)
                {
                    c.end = position(e.position);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .bg(ink::paper())
                    .rounded_md()
                    .p_1()
                    .child(
                        button("取消")
                            .on_click(cx.listener(|s, _, w, cx| s.dismiss_picture(w, cx))),
                    )
                    .child(
                        button(if c.busy {
                            "处理中…"
                        } else {
                            "应用裁剪"
                        })
                        .bg(ink::active())
                        .on_click(cx.listener(|s, _, w, cx| s.save_crop(w, cx))),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{crop_copy, fs};
    #[test]
    fn copy_leaves_original_intact() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        let src = dir.path().join("original.png");
        image::RgbaImage::new(80, 40).save(&src).unwrap();
        let bytes = fs::read(&src).unwrap();
        let link = crop_copy(&note, &bytes, [0.25, 0., 0.75, 0.5]).unwrap();
        assert_eq!(image::image_dimensions(link.path()).unwrap(), (40, 20));
        assert_eq!(fs::read(&src).unwrap(), bytes);
    }
}
