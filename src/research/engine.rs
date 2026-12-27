//! Shared PDFium engine. Load only from the executable directory or an explicit absolute path.
use pdfium_render::prelude::*;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
type Result<T> = std::result::Result<T, String>;
fn engine() -> Result<&'static Pdfium> {
    static INSTANCE: OnceLock<Result<Pdfium>> = OnceLock::new();
    INSTANCE
        .get_or_init(|| {
            let lib = if let Some(p) = crate::platform::runtime_var("PDFIUM") {
                PathBuf::from(p)
            } else {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                exe.with_file_name(Pdfium::pdfium_platform_library_name())
            };
            if !lib.is_absolute() {
                return Err("请为 PDFium 设置绝对路径".into());
            }
            Pdfium::bind_to_library(&lib)
                .map(Pdfium::new)
                .map_err(|e| format!("无法加载 PDFium：{e:?}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}
fn error(e: PdfiumError) -> String {
    format!("PDF 处理失败：{e:?}")
}
pub(super) struct Document(PdfDocument<'static>);
#[derive(Clone, Copy)]
pub(super) struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
struct Glyph {
    area: Area,
    ch: char,
}
pub(super) struct Page {
    pub extractable: bool,
    pub number: usize,
    pub width: f32,
    pub height: f32,
    pub image: Arc<gpui::RenderImage>,
    pub notes: Vec<String>,
    glyphs: Vec<Glyph>,
    config: PdfRenderConfig,
}
impl Page {
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.glyphs
            .iter()
            .enumerate()
            .filter(|(_, g)| g.area.w > 0. && g.area.h > 0.)
            .min_by_key(|(_, g)| {
                let r = g.area;
                let dx = (x - r.x - r.w / 2.).abs();
                let dy = ((y - r.y - r.h / 2.).abs() - r.h / 2.).max(0.);
                (dx * dx + 4. * dy * dy) as u64
            })
            .map(|(i, _)| i)
    }
    fn slice(&self, (a, b): (usize, usize)) -> &[Glyph] {
        self.glyphs.get(a.min(b)..=a.max(b)).unwrap_or_default()
    }
    pub fn selected(&self, r: Option<(usize, usize)>) -> String {
        let Some(r) = r else { return String::new() };
        self.slice(r)
            .iter()
            .map(|g| g.ch)
            .collect::<String>()
            .trim()
            .to_owned()
    }
    pub fn lines(&self, r: (usize, usize)) -> Vec<Area> {
        let mut result: Vec<Area> = vec![];
        for g in self.slice(r) {
            let b = g.area;
            if b.w <= 0. || b.h <= 0. || g.ch.is_control() {
                continue;
            }
            if let Some(a) = result.last_mut()
                && (a.y + a.h / 2. - b.y - b.h / 2.).abs() < a.h.max(b.h) * 0.55
                && b.x <= a.x + a.w + b.h
                && b.x + b.w >= a.x - b.h
            {
                let right = (a.x + a.w).max(b.x + b.w);
                let bottom = (a.y + a.h).max(b.y + b.h);
                a.x = a.x.min(b.x);
                a.y = a.y.min(b.y);
                a.w = right - a.x;
                a.h = bottom - a.y;
            } else {
                result.push(b)
            }
        }
        result
    }
}
fn pixels(page: &PdfPage, config: &PdfRenderConfig) -> Result<image::RgbaImage> {
    let bitmap = page.render_with_config(config).map_err(error)?;
    let mut rgba = bitmap.as_rgba_bytes();
    for c in rgba.chunks_exact_mut(4) {
        c.swap(0, 2);
        let alpha = c[3] as u16;
        for v in &mut c[..3] {
            *v = ((*v as u16 * alpha + 127) / 255) as u8;
        }
    }
    image::RgbaImage::from_raw(bitmap.width() as u32, bitmap.height() as u32, rgba)
        .ok_or("无效的 PDF 页面".into())
}
pub(crate) fn raster(bytes: Vec<u8>) -> Result<image::RgbaImage> {
    let doc = engine()?
        .load_pdf_from_byte_vec(bytes, None)
        .map_err(error)?;
    let p = doc.pages().get(0).map_err(error)?;
    let scale = crate::latex::RASTER_SCALE;
    let w = (p.width().value * scale).ceil() as i32;
    let h = (p.height().value * scale).ceil() as i32;
    if w <= 0 || h <= 0 || w > 8192 || h > 4096 || w * h > 12_000_000 {
        return Err("公式图像过大".into());
    }
    pixels(
        &p,
        &PdfRenderConfig::new()
            // Fixed dimensions alone leave the page transform at 1x.
            .scale_page_by_factor(scale)
            .set_clear_color(PdfColor::new(0, 0, 0, 0))
            .render_form_data(false),
    )
}
impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        use std::io::Read;
        const LIMIT: u64 = 256 * 1024 * 1024;
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        if size > LIMIT {
            return Err("PDF 超过 256 MiB".into());
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > LIMIT {
            return Err("PDF 超过 256 MiB".into());
        }
        engine()?
            .load_pdf_from_byte_vec(bytes, None)
            .map(Self)
            .map_err(error)
    }
    pub fn len(&self) -> usize {
        self.0.pages().len() as usize
    }
    pub fn page(&self, number: usize) -> Result<Page> {
        if number == 0 || number > self.len() {
            return Err("PDF 页码超出范围".into());
        }
        let page = self.0.pages().get((number - 1) as _).map_err(error)?;
        let config = PdfRenderConfig::new()
            .set_target_width(1440)
            .set_maximum_height(2400)
            .render_annotations(true)
            .render_form_data(false);
        let bitmap = pixels(&page, &config)?;
        let mut glyphs = vec![];
        let extractable = self
            .0
            .permissions()
            .can_extract_text_and_graphics()
            .unwrap_or(false);
        if extractable && let Ok(text) = page.text() {
            for c in text.chars().iter().take(50000) {
                let Some(ch) = c.unicode_char() else { continue };
                let b = c
                    .loose_bounds()
                    .or_else(|_| c.tight_bounds())
                    .unwrap_or_else(|_| PdfRect::new_from_values(0., 0., 0., 0.));
                let Ok((x, y)) = page.points_to_pixels(b.left(), b.top(), &config) else {
                    continue;
                };
                let Ok((r, t)) = page.points_to_pixels(b.right(), b.bottom(), &config) else {
                    continue;
                };
                let area = Area {
                    x: x.min(r) as f32,
                    y: y.min(t) as f32,
                    w: x.abs_diff(r) as f32,
                    h: y.abs_diff(t) as f32,
                };
                glyphs.push(Glyph { area, ch });
            }
        }
        let notes = page
            .annotations()
            .iter()
            .filter_map(|a| a.contents())
            .filter(|s| !s.trim().is_empty())
            .take(100)
            .collect();
        Ok(Page {
            extractable,
            number,
            notes,
            width: bitmap.width() as f32,
            height: bitmap.height() as f32,
            image: Arc::new(gpui::RenderImage::new([image::Frame::new(bitmap)])),
            glyphs,
            config,
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = self.0.save_to_bytes().map_err(error)?;
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效路径")?)
            .map_err(|e| e.to_string())?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist_noclobber(path).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn mark(&mut self, p: &Page, range: (usize, usize), kind: i32, note: &str) -> Result<()> {
        if !self
            .0
            .permissions()
            .can_add_or_modify_text_annotations()
            .map_err(error)?
        {
            return Err("文档不允许批注".into());
        }
        let mut page = self.0.pages().get((p.number - 1) as _).map_err(error)?;
        let mut rects = vec![];
        for line in p.lines(range) {
            let (x, y) = page
                .pixels_to_points(line.x as _, line.y as _, &p.config)
                .map_err(error)?;
            let (u, v) = page
                .pixels_to_points((line.x + line.w) as _, (line.y + line.h) as _, &p.config)
                .map_err(error)?;
            rects.push(PdfRect::new_from_values(
                y.value.min(v.value),
                x.value.min(u.value),
                y.value.max(v.value),
                x.value.max(u.value),
            ));
        }
        let first = rects.first().ok_or("未选择文字")?;
        if kind == 6 {
            let mut a = page
                .annotations_mut()
                .create_text_annotation(note)
                .map_err(error)?;
            return a
                .set_bounds(PdfRect::new_from_values(
                    first.top().value - 16.,
                    first.left().value,
                    first.top().value,
                    first.left().value + 16.,
                ))
                .map_err(error);
        }
        let mut bounds = *first;
        for r in &rects {
            bounds = PdfRect::new_from_values(
                bounds.bottom().value.min(r.bottom().value),
                bounds.left().value.min(r.left().value),
                bounds.top().value.max(r.top().value),
                bounds.right().value.max(r.right().value),
            );
        }
        let mut a = if matches!(kind, 4 | 15 | 16) {
            PdfPageAnnotation::Highlight(
                page.annotations_mut()
                    .create_highlight_annotation()
                    .map_err(error)?,
            )
        } else {
            PdfPageAnnotation::Underline(
                page.annotations_mut()
                    .create_underline_annotation()
                    .map_err(error)?,
            )
        };
        a.set_bounds(bounds).map_err(error)?;
        a.set_stroke_color(match kind {
            4 => PdfColor::YELLOW.with_alpha(110),
            15 => PdfColor::new(45, 196, 110, 110),
            16 => PdfColor::new(65, 145, 255, 110),
            _ => PdfColor::BLUE,
        })
        .map_err(error)?;
        for r in rects {
            let points = match &mut a {
                PdfPageAnnotation::Highlight(h) => h.attachment_points_mut(),
                PdfPageAnnotation::Underline(u) => u.attachment_points_mut(),
                _ => unreachable!(),
            };
            points
                .create_attachment_point_at_end(PdfQuadPoints::from_rect(&r))
                .map_err(error)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the PDFium shared library"]
    fn portable_pdf_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("原文.pdf");
        let file = source.as_path();
        let mut fixture = engine().unwrap().create_new_pdf().unwrap();
        let font = fixture.fonts_mut().helvetica();
        {
            let mut page = fixture
                .pages_mut()
                .create_page_at_start(PdfPagePaperSize::a4())
                .unwrap();
            page.objects_mut()
                .create_text_object(
                    PdfPoints::new(24.),
                    PdfPoints::new(500.),
                    "Selection test PDF",
                    font,
                    PdfPoints::new(18.),
                )
                .unwrap();
        }
        let original = fixture.save_to_bytes().unwrap();
        std::fs::write(file, &original).unwrap();
        let pixels = raster(original.clone()).unwrap();
        assert!(pixels.pixels().any(|p| p[3] > 0));
        let mut doc = Document::open(file).unwrap();
        let p = doc.page(1).unwrap();
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        crate::research::portable::check_crop(&p);
        let region = (0, 5);
        assert_eq!(p.selected(Some(region)), "Select");
        assert!(p.width > 0. && p.height > 0. && p.image.as_bytes(0).is_some());
        let r = p.glyphs[0].area;
        assert_eq!(p.hit(r.x + r.w / 2., r.y + r.h / 2.), Some(0));
        assert!(!p.lines(region).is_empty());
        for kind in [4, 5, 6] {
            doc.mark(&p, region, kind, "中文批注").unwrap();
        }
        let out = dir.path().join("论文.pdf");
        doc.save(&out).unwrap();
        assert!(doc.save(&out).is_err());
        let reopened = Document::open(&out).unwrap();
        let page = reopened.0.pages().get(0).unwrap();
        assert!(page.annotations().len() >= 3);
        assert!(
            reopened
                .page(1)
                .unwrap()
                .notes
                .iter()
                .any(|s| s == "中文批注")
        );
        assert!(
            page.annotations()
                .iter()
                .any(|a| a.contents().as_deref() == Some("中文批注"))
        );
        assert_eq!(std::fs::read(file).unwrap(), original);
    }
}
