use super::*;
use std::{io::Read, sync::Arc};
#[derive(Default)]
pub(super) struct Background {
    attempted: Option<PathBuf>,
    picture: Option<Arc<RenderImage>>,
    task: Option<Task<()>>,
    notice: Option<&'static str>,
}

fn load(path: &Path) -> Result<Arc<RenderImage>, &'static str> {
    const LIMIT: u64 = 24 * 1024 * 1024;
    if !path.is_absolute() || !path.metadata().is_ok_and(|m| m.is_file()) {
        return Err("找不到背景图片，请重新选择");
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "无法读取背景图片")?;
    if bytes.len() as u64 > LIMIT {
        return Err("请选择不超过 24 MB 的图片");
    }
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别图片")?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP)
    ) {
        return Err("请选择 PNG、JPEG 或 WebP 图片");
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| "图片损坏或尺寸过大")?;
    use image::ImageDecoder;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut decoded = image::DynamicImage::from_decoder(decoder).map_err(|_| "无法解码图片")?;
    if decoded.width() > 2560 || decoded.height() > 2560 {
        decoded = decoded.thumbnail(2560, 2560);
    }
    decoded.apply_orientation(orientation);
    let mut pixels = decoded.into_rgba8();
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
        let a = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}
// Use the worst possible image pixel for the current text and paper.
fn max_readable_opacity(paper: Rgba, text: Rgba, requested: i32, minimum: f64) -> i32 {
    let lum = |color: Rgba, amount: f32, pixel: f32| {
        let mix = |c: f32| ((c * (1. - amount) + pixel * amount) * 255.).round() as u32;
        extras::luminance((mix(color.r) << 16) | (mix(color.g) << 8) | mix(color.b))
    };
    let fg = lum(text, 0., 0.);
    let dark = fg > lum(paper, 0., 0.);
    (1..=requested)
        .rev()
        .find(|n| {
            let bg = lum(paper, *n as f32 / 100., if dark { 1. } else { 0. });
            let (lighter, darker) = if dark { (fg, bg) } else { (bg, fg) };
            (lighter + 0.05) / (darker + 0.05) >= minimum
        })
        .unwrap_or(0)
}
impl Settings {
    fn effective_opacity(&self) -> i32 {
        let paper = self.values.page_color();
        let body = max_readable_opacity(paper, ink::text(), self.values.wallpaper_opacity, 4.5);
        let links = max_readable_opacity(paper, ink::accent(), body, 3.);
        max_readable_opacity(paper, ink::muted(), links, 3.)
    }
    pub(crate) fn background_layer(&self) -> Option<Div> {
        let image = self.background.picture.clone()?;
        let opacity = self.effective_opacity() as f32 / 100.;
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .bg(self.values.page_color())
                .child(
                    div()
                        .size_full()
                        .opacity(opacity)
                        .child(img(image).size_full().object_fit(ObjectFit::Cover)),
                ),
        )
    }
}
impl Editor {
    pub(crate) fn prepare_background(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.settings;
        if s.background.attempted == s.values.wallpaper {
            return;
        }
        if let Some(old) = s.background.picture.take() {
            let _ = w.drop_image(old);
        }
        s.background = Background {
            attempted: s.values.wallpaper.clone(),
            ..Default::default()
        };
        if let Some(path) = s.values.wallpaper.clone() {
            self.load_background(path, false, w, cx);
        }
    }
    fn load_background(
        &mut self,
        path: PathBuf,
        selected: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = path.clone();
        let job = cx.background_executor().spawn(async move { load(&source) });
        self.settings.background.notice = None;
        self.settings.background.task = Some(cx.spawn_in(w, async move |editor, cx| {
            let result = job.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                let b = &mut s.settings.background;
                b.task = None;
                match result {
                    Ok(pic) => {
                        if let Some(old) = b.picture.replace(pic) {
                            let _ = w.drop_image(old);
                        }
                        b.attempted = Some(path.clone());
                        if selected {
                            s.settings.values.wallpaper = Some(path);
                            s.save_background(cx);
                        }
                    }
                    Err(msg) => b.notice = Some(msg),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn save_background(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.settings;
        s.error = s
            .file
            .as_ref()
            .and_then(|p| s.values.save(p).err())
            .map(|e| format!("设置未保存：{e}"));
        cx.notify();
    }
    fn choose_background(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择背景图片".into()),
        });
        cx.spawn_in(w, async move |editor, cx| {
            let result = pick.await;
            let _ = editor.update_in(cx, |s, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(p) = paths.into_iter().next() {
                        s.load_background(p, true, w, cx);
                    }
                }
                Ok(Ok(None)) => (),
                _ => {
                    s.settings.background.notice = Some("无法打开图片选择窗口");
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
impl Editor {
    pub(super) fn background_settings(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let path = s.values.wallpaper.as_ref();
        let mut view = div().flex().flex_col().gap_1().flex_shrink_0().child(
            panel::row().child(crate::locale::tr("背景图片")).child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        button(if path.is_some() {
                            "更换图片"
                        } else {
                            "选择图片"
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.choose_background(w, cx))),
                    )
                    .when(path.is_some(), |d| {
                        d.child(button("移除").on_click(cx.listener(|s, _, w, cx| {
                            s.settings.values.wallpaper = None;
                            s.prepare_background(w, cx);
                            s.save_background(cx);
                        })))
                    }),
            ),
        );
        if s.background.task.is_some() {
            view = view.child(crate::locale::tr("正在加载背景图片…"));
        } else if let Some(msg) = s.background.notice {
            view = view.child(div().text_xs().text_color(ink::danger()).child(msg));
        }
        if let Some(path) = path {
            view = view.child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .truncate()
                    .child(workspace::label(path)),
            );
        }
        if let Some(layer) = s.background_layer() {
            if s.effective_opacity() < s.values.wallpaper_opacity {
                view = view.child(div().text_xs().child(format!(
                    "为保证文字清晰，实际显示 {}%",
                    s.effective_opacity()
                )));
            }
            let adjust = |label: &'static str, step: i32, cx: &mut Context<Self>| {
                button(label)
                    .id(("wallpaper", usize::from(step > 0)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let value = &mut s.settings.values.wallpaper_opacity;
                        *value = (*value + step).clamp(0, 25);
                        s.save_background(cx);
                    }))
            };
            view = view
                .child(
                    div()
                        .relative()
                        .overflow_hidden()
                        .rounded_md()
                        .h(px(78.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(layer)
                        .child(
                            div()
                                .relative()
                                .text_color(ink::text())
                                .child(crate::locale::tr("墨页 · 在这里写下你的想法。")),
                        ),
                )
                .child(
                    panel::row().child(crate::locale::tr("图片不透明度")).child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(adjust("−", -5, cx))
                            .child(format!("{}%", s.values.wallpaper_opacity))
                            .child(adjust("+", 5, cx)),
                    ),
                );
        }
        view.child(
            div()
                .text_xs()
                .text_color(ink::muted())
                .child(crate::locale::tr(
                    "PNG、JPEG、WebP · 仅保存本机路径，不随笔记导出",
                )),
        )
    }
}
#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("background.png");
    let original = include_bytes!("../../assets/icons/Moyink.png");
    fs::write(&photo, original).unwrap();
    let text = "墨页 · 清晰的文字 e\u{301} 🌿\n\n".repeat(240);
    editor.update(cx, |s, cx| {
        s.settings.file = Some(dir.path().join("prefs.json"));
        s.doc = text.clone();
        s.saved = text.clone();
        s.blocks = blocks(&text);
        cx.notify();
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            let mut anchor = px(0.);
            for i in 0..9 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(900))
                    .await;
                for _ in 0..120 {
                    if !cx
                        .update(|_, cx| editor.read(cx).settings.background.task.is_some())
                        .unwrap()
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                }
                cx.update(|w, cx| {
                    editor.update(cx, |s, cx| {
                        assert_eq!(s.snapshot(cx), text);
                        assert!(!s.dirty);
                        if i > 1 {
                            assert_eq!(anchor, s.sheet.offset().y);
                        }
                        match i {
                            0 => s.sheet.set_offset(point(px(0.), px(-2400.))),
                            1 => {
                                anchor = s.sheet.offset().y;
                                assert!(anchor < px(0.));
                                s.load_background(photo.clone(), true, w, cx);
                            }
                            2 => {
                                assert!(
                                    s.settings.background_layer().is_some(),
                                    "background: {:?}",
                                    s.settings.background.notice
                                );
                                s.settings.values.wallpaper_opacity = 20;
                                s.save_background(cx);
                            }
                            3 => {
                                s.settings.values.mode = Mode::Dark;
                                s.settings.apply_theme(w, cx);
                                s.toggle_settings(w, cx);
                            }
                            4 => {
                                assert!(ink::dark());
                                assert!(s.settings.window.is_some());
                                s.load_background(dir.path().join("missing"), true, w, cx);
                            }
                            5 => {
                                assert!(s.settings.background_layer().is_some());
                                assert!(s.settings.background.notice.is_some());
                                assert_eq!(fs::read(&photo).unwrap(), original.as_slice());
                                fs::remove_file(&photo).unwrap();
                                s.settings.values.wallpaper = None;
                            }
                            6 => {
                                assert!(s.settings.background_layer().is_none());
                                s.settings.values = serde_json::from_slice(
                                    &fs::read(dir.path().join("prefs.json")).unwrap(),
                                )
                                .unwrap();
                                assert_eq!(s.settings.values.wallpaper_opacity, 20);
                            }
                            7 => {
                                assert!(s.settings.background_layer().is_none());
                                assert!(s.settings.background.notice.is_some());
                                s.settings.values.wallpaper = None;
                                s.save_background(cx);
                            }
                            _ => assert!(s.settings.background.notice.is_none()),
                        }
                        eprintln!(
                            "背景测试 {i} scroll={:?} dirty={}",
                            s.sheet.offset().y,
                            s.dirty
                        );
                        cx.notify();
                    })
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
    #[test]
    fn wallpaper_contrast() {
        use super::{max_readable_opacity, rgb};
        let readable = |paper, text, n| max_readable_opacity(paper, text, n, 4.5);
        assert_eq!(
            max_readable_opacity(rgb(0xfffcf4), rgb(0x586c64), 10, 3.),
            10
        );
        assert_eq!(
            max_readable_opacity(rgb(0x191d20), rgb(0x8cdcc1), 10, 3.),
            10
        );
        assert_eq!(readable(rgb(0xffffff), rgb(0x23332f), 10), 10);
        assert_eq!(readable(rgb(0x191d20), rgb(0xe5eae7), 10), 10);
        assert!(readable(rgb(0xffffff), rgb(0x757575), 25) < 5);
        assert!(readable(rgb(0x000000), rgb(0x777777), 25) < 10);
    }
    use super::{Values, load};
    use std::fs;
    #[test]
    fn wallpaper_local_formats_and_limit() {
        let tmp = tempfile::tempdir().unwrap();
        for ext in ["jpg", "webp", "png"] {
            let path = tmp.path().join(format!("picture.{ext}"));
            image::RgbImage::new(16, 16).save(&path).unwrap();
            assert!(load(&path).is_ok());
        }
        let large = tmp.path().join("large.png");
        fs::File::create(&large)
            .unwrap()
            .set_len(24 * 1024 * 1024 + 1)
            .unwrap();
        assert!(matches!(load(&large), Err("请选择不超过 24 MB 的图片")));
    }
    #[test]
    fn wallpaper_survives_restart_and_missing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let photo = tmp.path().join("写作背景.png");
        let prefs = tmp.path().join("settings.json");
        let data = include_bytes!("../../assets/icons/Moyink.png");
        fs::write(&photo, data).unwrap();
        let mut v: Values = serde_json::from_str("{}").unwrap();
        assert_eq!(v.wallpaper_opacity, 10);
        assert!(v.wallpaper.is_none());
        v.wallpaper = Some(photo.clone());
        v.wallpaper_opacity = 15;
        v.save(&prefs).unwrap();
        let mut saved: Values = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
        assert_eq!(saved, v);
        assert!(saved.same_layout(&Values::default()));
        assert!(load(saved.wallpaper.as_ref().unwrap()).is_ok());
        assert_eq!(fs::read(&photo).unwrap(), data.as_slice());
        fs::remove_file(&photo).unwrap();
        assert!(load(&photo).is_err());
        fs::write(&photo, b"bad image").unwrap();
        assert!(load(&photo).is_err());
        saved.wallpaper_opacity = 100;
        saved.clamp_metrics();
        assert_eq!(saved.wallpaper_opacity, 25);
        saved.wallpaper = None;
        saved.save(&prefs).unwrap();
        assert!(!fs::read_to_string(prefs).unwrap().contains("写作背景.png"));
    }
}
