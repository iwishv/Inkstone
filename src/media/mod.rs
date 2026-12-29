use super::*;
mod crop;
pub(super) mod figures;
pub(crate) mod manager;
pub(crate) mod pair;
use std::{
    cell::Cell,
    fs,
    io::{self, Write},
    path::Path,
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Media {
    crop: Option<crop::Crop>,
    preview: Option<(ImageSource, FocusHandle)>,
    figures: Rc<figures::Figures>,
    pub centers: Vec<Pixels>,
    pub pending: Option<Import>,
    resize: Option<Resize>,
}
struct Resize {
    align: pulldown_cmark::Alignment,
    marker: Range<usize>,
    start: Pixels,
    original: f32,
    width: u32,
    before: String,
}
pub(super) struct Import {
    images: Vec<Vec<u8>>,
    range: Range<usize>,
    separate: bool,
    before: String,
}

const LIMIT: usize = 64 * 1024 * 1024;

fn format(bytes: &[u8]) -> io::Result<&'static str> {
    if bytes.len() > LIMIT {
        return Err(io::Error::other("单张图片不能超过 64 MB"));
    }
    use image::ImageFormat::*;
    let unsupported = || io::Error::other("请使用 PNG、JPEG、GIF、WebP、BMP 或 TIFF 图片");
    let kind = image::guess_format(bytes).map_err(|_| unsupported())?;
    let ext = match kind {
        Png => "png",
        Jpeg => "jpg",
        Gif => "gif",
        WebP => "webp",
        Bmp => "bmp",
        Tiff => "tiff",
        _ => return Err(unsupported()),
    };
    let (w, h) = image::ImageReader::with_format(io::Cursor::new(bytes), kind)
        .into_dimensions()
        .map_err(|_| io::Error::other("图片无法读取"))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 80_000_000 {
        return Err(io::Error::other("图片尺寸超出范围"));
    }
    Ok(ext)
}

pub(crate) fn attachments(note: &Path, images: &[Vec<u8>]) -> io::Result<Vec<String>> {
    let files = stage_images(note, images)?;
    files
        .into_iter()
        .map(|file| {
            let (_, path) = file.keep()?;
            Ok(format!("![](assets/{})", workspace::label(&path)))
        })
        .collect()
}

fn stage_images(note: &Path, images: &[Vec<u8>]) -> io::Result<Vec<tempfile::NamedTempFile>> {
    let formats = images
        .iter()
        .map(|b| format(b))
        .collect::<io::Result<Vec<_>>>()?;
    let dir = note
        .parent()
        .ok_or_else(|| io::Error::other("无法定位笔记目录"))?
        .join("assets");
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(io::Error::other("assets 必须是普通文件夹"));
    }
    let mut files = vec![];
    for (bytes, ext) in images.iter().zip(formats) {
        let mut file = tempfile::Builder::new()
            .prefix("image-")
            .suffix(&format!(".{ext}"))
            .tempfile_in(&dir)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        files.push(file);
    }
    Ok(files)
}

fn read_files(paths: &[PathBuf]) -> io::Result<Vec<Vec<u8>>> {
    let mut size = 0u64;
    let mut images = vec![];
    for path in paths {
        let meta = fs::metadata(path)?;
        size = size.saturating_add(meta.len());
        if !meta.is_file() || size > LIMIT as u64 {
            return Err(io::Error::other("请拖入总计不超过 64 MB 的图片文件"));
        }
        let data = fs::read(path)?;
        format(&data)?;
        images.push(data);
    }
    Ok(images)
}

pub(crate) fn image_path(note: Option<&std::path::Path>, url: &str) -> Option<PathBuf> {
    if url.starts_with("file://") {
        let parsed = reqwest::Url::parse(url).ok()?;
        if parsed.host_str().is_some() {
            return None;
        }
        return parsed.to_file_path().ok();
    }
    if url.starts_with("//") || url.contains("://") || url.starts_with("data:") {
        return None;
    }
    let path = PathBuf::from(
        percent_encoding::percent_decode_str(url)
            .decode_utf8()
            .ok()?
            .as_ref(),
    );
    #[cfg(windows)]
    if path.as_os_str().to_string_lossy().starts_with("\\\\")
        || path.to_string_lossy().starts_with("//")
    {
        return None;
    }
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
    #[cfg(windows)]
    assert_eq!(
        image_path(None, "file:///C:/Notes/fig.png"),
        Some(PathBuf::from("C:/Notes/fig.png"))
    );
    #[cfg(unix)]
    assert_eq!(
        image_path(None, "file:///tmp/fig.png"),
        Some(PathBuf::from("/tmp/fig.png"))
    );
}

impl Editor {
    fn enlarge(&mut self, source: ImageSource, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending
            || self.media.resize.is_some()
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return;
        }
        let focus = cx.focus_handle();
        w.focus(&focus);
        self.media.preview = Some((source, focus));
        cx.notify();
    }
    fn dismiss_picture(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.media.crop = None;
        self.media.preview = None;
        w.focus(&self.focus);
        cx.notify();
    }
    fn zoomable(source: ImageSource, cx: &mut Context<Self>) -> Img {
        img(source.clone())
            .object_fit(ObjectFit::Contain)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if e.click_count < 2 {
                        return;
                    }
                    s.enlarge(source.clone(), w, cx);
                }),
            )
    }
    pub(crate) fn picture_preview(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (source, focus) = self.media.preview.as_ref()?;
        if self.media.crop.is_some() {
            return Some(self.crop_view(window, source.clone(), focus, cx));
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x071311e8))
                .p_8()
                .track_focus(focus)
                .on_action(cx.listener(|s, _: &Finish, w, cx| {
                    cx.stop_propagation();
                    s.dismiss_picture(w, cx);
                }))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    w.prevent_default();
                    if e.keystroke.key == "escape" {
                        s.dismiss_picture(w, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.dismiss_picture(w, cx);
                    }),
                )
                .child(
                    img(source.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    div()
                        .absolute()
                        .right_4()
                        .top_2()
                        .text_sm()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .child(crate::locale::tr("关闭  Esc ×")),
                ),
        )
    }
    pub(crate) fn image_group(&self, b: &Block, base: usize, cx: &mut Context<Self>) -> Div {
        let paired =
            b.paired || (b.centered && b.images.len() == 2 && b.sizes.iter().all(Option::is_none));
        let mut figures = div()
            .w_full()
            .min_w_0()
            .when(paired, |d| d.flex().items_center().gap_3());
        for (n, url) in b.images.iter().enumerate() {
            let meta = b.sizes.get(n).and_then(Option::as_ref);
            let figure = if figures::trusted(url) {
                self.remote_figure(url, meta, base, b.source.start, cx)
            } else if let Some(path) = image_path(self.path.as_deref(), url) {
                let label = format!("图片无法加载：{}", path.display());
                self.picture(
                    Self::zoomable(path.into(), cx)
                        .with_fallback(move || div().child(label.clone()).into_any_element()),
                    meta,
                    base,
                    b.source.start,
                    cx,
                )
            } else {
                div().child(crate::locale::tr("仅支持本地图片和 ar5iv 论文插图"))
            };
            figures = figures.child(if paired {
                div().min_w_0().flex_1().child(figure)
            } else {
                figure
            });
        }
        figures
    }
    pub(super) fn paste_image(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return false;
        }
        let Some(clipboard) = cx.read_from_clipboard() else {
            return false;
        };
        let images: Vec<_> = clipboard
            .into_entries()
            .filter_map(|e| match e {
                ClipboardEntry::Image(image) => Some(image.bytes),
                _ => None,
            })
            .collect();
        if images.is_empty() {
            return false;
        }
        let before = self.snapshot(cx);
        let end = before.len();
        let range = self.selection_range().unwrap_or(end..end);
        self.import_images(
            Import {
                images,
                range,
                before,
                separate: self.active.is_none(),
            },
            w,
            cx,
        );
        true
    }
    pub(super) fn drop_images(
        &mut self,
        paths: &ExternalPaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending || paths.paths().is_empty() {
            return;
        }
        if self.raw || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            self.message = "请先结束源码编辑或输入法选词".into();
            cx.notify();
            return;
        }
        let images = match read_files(paths.paths()) {
            Ok(images) => images,
            Err(e) => {
                self.message = e.to_string();
                cx.notify();
                return;
            }
        };
        let before = self.snapshot(cx);
        let slot = self
            .media
            .centers
            .partition_point(|y| *y < w.mouse_position().y);
        let rows = self.layout_cache.rows();
        let i = rows.get(slot).copied().unwrap_or_else(|| {
            let mut i = self.layout_cache.range.end;
            while self.layout_cache.hidden(i) {
                i += 1;
            }
            i
        });
        let at = if i < self.blocks.len() {
            self.block_start(i)
        } else {
            before.len()
        };
        self.import_images(
            Import {
                images,
                range: at..at,
                before,
                separate: true,
            },
            w,
            cx,
        );
    }
    pub(super) fn import_images(&mut self, import: Import, w: &mut Window, cx: &mut Context<Self>) {
        if import.before != self.snapshot(cx) {
            self.message = "笔记已改变，请重新插入图片".into();
            cx.notify();
            return;
        }
        let Some(path) = &self.path else {
            self.media.pending = Some(import);
            self.message = "请先保存笔记，以便创建附件目录".into();
            self.save_then(None, w, cx);
            return;
        };
        let links = match attachments(path, &import.images) {
            Ok(links) => links,
            Err(e) => {
                self.message = format!("图片导入失败：{e}");
                cx.notify();
                return;
            }
        };
        let gap = self.newline.repeat(2);
        let mut md = links.join(if import.separate { &gap } else { " " });
        if import.separate {
            if import.range.start > 0 && !import.before[..import.range.start].ends_with(&gap) {
                md.insert_str(0, &gap);
            }
            if import.range.end < import.before.len() {
                md.push_str(&gap);
            }
        }
        self.tools.close();
        self.splice_doc(import.range, &md, w, cx);
        self.message = format!("已插入 {} 张图片", links.len());
    }

    pub(super) fn picture(
        &self,
        image: impl IntoElement + Styled,
        meta: Option<&document::ImageSize>,
        base: usize,
        source: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        use pulldown_cmark::Alignment::{Center, Left, Right};
        let align = meta.map_or(Center, |m| m.align);
        let row = div().w_full().flex();
        let row = match align {
            Left => row,
            Right => row.justify_end(),
            _ => row.justify_center(),
        };
        let image = image.max_w_full();
        let Some(meta) = meta else {
            return row.child(image.max_h(px(560.)));
        };
        let marker = base + (meta.marker.start - source)..base + (meta.marker.end - source);
        let width = self
            .media
            .resize
            .as_ref()
            .filter(|drag| drag.marker == marker)
            .map(|r| r.width)
            .or(meta.width);
        let measured = Rc::new(Cell::new(0f32));
        let read = measured.clone();
        let image = if let Some(width) = width {
            image.w(px(width as f32))
        } else {
            image.max_h(px(560.))
        };
        let handle = div()
            .absolute()
            .bottom_0()
            .when(align == Right, |d| d.left_0())
            .when(align != Right, |d| d.right_0())
            .size(px(18.))
            .rounded_sm()
            .bg(rgb(0x206c5b))
            .cursor(CursorStyle::ResizeUpLeftDownRight)
            .text_color(rgb(0xffffff))
            .text_xs()
            .text_center()
            .line_height(px(18.))
            .child(if align == Right { "↙" } else { "↘" })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let original = read.get();
                    if original <= 0. || s.pending {
                        return;
                    }
                    s.media.resize = Some(Resize {
                        align,
                        marker: marker.clone(),
                        start: e.position.x,
                        original,
                        width: original.round() as u32,
                        before: s.snapshot(cx),
                    });
                    cx.notify();
                }),
            );
        row.child(
            div()
                .relative()
                .max_w_full()
                .child(image)
                .child(handle)
                .on_children_prepainted(move |children, _, _| {
                    if let Some(bounds) = children.first() {
                        measured.set(bounds.size.width.into());
                    }
                }),
        )
    }

    pub(super) fn resize_move(
        &mut self,
        e: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = &mut self.media.resize
            && e.pressed_button == Some(MouseButton::Left)
        {
            let limit =
                f32::from(self.sheet.bounds().size.width).min(self.settings.values.width()) - 64.;
            let scale = match r.align {
                pulldown_cmark::Alignment::Left => 1.,
                pulldown_cmark::Alignment::Right => -1.,
                _ => 2.,
            };
            r.width = (r.original + scale * f32::from(e.position.x - r.start))
                .round()
                .clamp(32., limit.max(32.)) as u32;
            self.message = format!("图片宽度：{} px", r.width);
            cx.notify();
        }
    }
    pub(super) fn resize_end(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.media.resize.take() else {
            return;
        };
        if r.original.round() as u32 == r.width || self.snapshot(cx) != r.before {
            return;
        }
        let parsed = blocks(&r.before);
        let Some(block) = parsed
            .iter()
            .find(|b| b.sizes.iter().flatten().any(|s| s.marker == r.marker))
        else {
            self.message = "图片位置已改变，请重新调整".into();
            cx.notify();
            return;
        };
        let suffix = document::ImageSize::suffix(Some(r.width), r.align, !block.align.is_empty());
        self.splice_doc(r.marker, &suffix, w, cx);
        self.finish(cx);
        self.follow = false;
        w.focus(&self.focus);
        self.message = format!("图片宽度已设为 {} px", r.width);
    }
}

#[cfg(feature = "layout-test")]
pub(super) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("插图.md");
    fs::write(&note, "").unwrap();
    let images =
        read_files(&[PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/Moyink.png")])
            .unwrap();
    editor.update(cx, |s, cx| {
        s.load(note.clone(), w, cx);
        s.import_images(
            Import {
                images,
                range: 0..0,
                before: String::new(),
                separate: true,
            },
            w,
            cx,
        );
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            let mut initial = String::new();
            for i in 0..12 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(420))
                    .await;
                if i == 9 || i == 10 {
                    for _ in 0..250 {
                        if cx
                            .update(|_, cx| editor.read(cx).media.crop.is_some())
                            .unwrap()
                            == (i == 9)
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(100))
                            .await;
                    }
                }
                cx.update(|w, cx| {
                    if i == 2 || i == 3 || i == 11 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-z").unwrap(), cx);
                    }
                    if i == 4 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-shift-z").unwrap(), cx);
                    }
                    if i == 7 {
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    }
                    editor.update(cx, |s, cx| {
                        let text = s.snapshot(cx);
                        eprintln!("media step {i}: {text}");
                        match i {
                            0 => {
                                let marker =
                                    blocks(&text)[0].sizes[0].as_ref().unwrap().marker.clone();
                                s.media.resize = Some(Resize {
                                    align: pulldown_cmark::Alignment::Center,
                                    marker,
                                    start: px(0.),
                                    original: 512.,
                                    width: 512,
                                    before: text,
                                });
                                s.resize_move(
                                    &MouseMoveEvent {
                                        pressed_button: Some(MouseButton::Left),
                                        position: point(px(-128.), px(0.)),
                                        ..Default::default()
                                    },
                                    w,
                                    cx,
                                );
                                s.resize_end(w, cx);
                            }
                            1 => {
                                assert!(text.starts_with("![|256](assets/"));
                                assert!(s.write_note(note.clone(), cx));
                                let saved = fs::read_to_string(&note).unwrap();
                                assert_eq!(
                                    blocks(&saved)[0].sizes[0].as_ref().unwrap().width,
                                    Some(256)
                                );
                            }
                            2 | 4 => {
                                assert!(text.starts_with("![](assets/"));
                                assert!(
                                    image_path(Some(&note), &blocks(&text)[0].images[0])
                                        .unwrap()
                                        .is_file()
                                );
                            }
                            5 => {
                                let p =
                                    image_path(Some(&note), &blocks(&text)[0].images[0]).unwrap();
                                s.enlarge(p.into(), w, cx);
                            }
                            6 => assert!(s.media.preview.is_some()),
                            7 => {
                                assert!(s.media.preview.is_none());
                                assert!(text.starts_with("![](assets/"));
                                assert_eq!(
                                    fs::read(
                                        image_path(Some(&note), &blocks(&text)[0].images[0])
                                            .unwrap()
                                    )
                                    .unwrap(),
                                    fs::read(
                                        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                                            .join("assets/icons/Moyink.png")
                                    )
                                    .unwrap()
                                );
                            }
                            8 => {
                                let url = blocks(&text)[0].images[0].clone();
                                let start = text.find(&url).unwrap();
                                initial = text;
                                s.start_crop(&url, start..start + url.len(), w, cx);
                            }
                            9 => {
                                assert!(s.media.crop.is_some());
                                s.save_crop(w, cx);
                            }
                            10 => {
                                assert_ne!(
                                    initial,
                                    text,
                                    "{} pending={}",
                                    s.message,
                                    s.media.crop.is_some()
                                );
                                let old = image_path(Some(&note), &blocks(&initial)[0].images[0])
                                    .unwrap();
                                assert_eq!(
                                    fs::read(old).unwrap(),
                                    fs::read("assets/icons/Moyink.png").unwrap()
                                );
                                assert!(
                                    image_path(Some(&note), &blocks(&text)[0].images[0])
                                        .unwrap()
                                        .is_file()
                                );
                            }
                            11 => assert_eq!(initial, text),
                            _ => assert!(text.is_empty()),
                        }
                    });
                })
                .unwrap();
            }
            drop(dir);
            std::process::exit(0);
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::{attachments, blocks, fs, read_files};
    #[test]
    fn attachments_roundtrip() {
        let root = tempfile::tempdir().unwrap();
        let note = root.path().join("论文.md");
        let paths = [
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/Moyink.png")
        ];
        let images = read_files(&paths).unwrap();
        let a = attachments(&note, &images).unwrap();
        let b = attachments(&note, &images).unwrap();
        assert_ne!(a, b);
        let parsed = blocks(&a[0]);
        let path = super::image_path(Some(&note), &parsed[0].images[0]).unwrap();
        assert!(path.starts_with(root.path().join("assets")));
        assert_eq!(fs::read(&path).unwrap(), images[0]);
        assert!(attachments(&note, &[vec![1, 2]]).is_err());
        assert_eq!(fs::read_dir(root.path().join("assets")).unwrap().count(), 2);
    }
    #[test]
    fn alignment_survives_width_change() {
        use pulldown_cmark::Alignment::{Center, Left, Right};
        for (align, width) in [
            (Left, None),
            (Right, Some(480)),
            (Center, Some(240)),
            (Center, None),
        ] {
            let suffix = crate::document::ImageSize::suffix(width, align, false);
            let doc = format!("![示意图{suffix}](assets/a.png \"标题\")");
            let b = blocks(&doc);
            let m = b[0].sizes[0].as_ref().unwrap();
            assert_eq!((m.align, m.width), (align, width));
            assert_eq!(&doc[m.marker.clone()], suffix);
            assert_eq!(b[0].text, "示意图");
        }
    }
    #[test]
    fn resize_keeps_caption_and_url() {
        let mut text = "前文\n\n![图一](assets/1.png \"标题\") ![图二|128](2.png)".to_string();
        let parsed = blocks(&text);
        let a = parsed[1].sizes[0].as_ref().unwrap();
        let b = parsed[1].sizes[1].as_ref().unwrap();
        assert_eq!(b.width, Some(128));
        text.replace_range(b.marker.clone(), "|256");
        text.replace_range(a.marker.clone(), "|320");
        let parsed = blocks(&text);
        assert_eq!(parsed[1].text, "图一 图二");
        assert!(text.contains("![图一|320](assets/1.png \"标题\")"));
        assert_eq!(parsed[1].images, ["assets/1.png", "2.png"]);
        assert_eq!(parsed[1].sizes[1].as_ref().unwrap().width, Some(256));
    }
}
