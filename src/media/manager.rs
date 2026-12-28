use super::*;
#[derive(Clone)]
pub(crate) struct Entry {
    pub url: String,
    pub detail: String,
    pub offset: usize,
    pub target: Option<Range<usize>>,
    pub path: Option<PathBuf>,
}

pub(crate) fn scan(doc: &str, note: Option<&Path>) -> Vec<Entry> {
    use pulldown_cmark::{Event, LinkType, Parser, Tag};
    let mut rows = Vec::new();
    let mut add = |url: String, offset: usize, target: Option<Range<usize>>| {
        let path = image_path(note, &url);
        let (detail, can_shrink) = match path.as_ref() {
            Some(p) => match fs::metadata(p) {
                Ok(m) if m.is_file() => {
                    let ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    (
                        format!("{} KiB", m.len().div_ceil(1024)),
                        matches!(ext.as_str(), "png" | "jpg" | "jpeg") && m.len() <= LIMIT as u64,
                    )
                }
                _ => ("失效 · 无法读取".into(), false),
            },
            None if url.starts_with("https://") || url.starts_with("http://") => {
                ("远程 · 未联网检查".into(), false)
            }
            None => ("无法定位".into(), false),
        };
        rows.push(Entry {
            url,
            detail,
            offset,
            target: target.filter(|_| can_shrink),
            path,
        });
    };
    let opts = pulldown_cmark::Options::ENABLE_MATH | pulldown_cmark::Options::ENABLE_TABLES;
    for (event, r) in Parser::new_ext(doc, opts).into_offset_iter() {
        match event {
            Event::Start(Tag::Image {
                dest_url,
                link_type,
                ..
            }) => {
                let target = (link_type == LinkType::Inline)
                    .then(|| {
                        let raw = &doc[r.clone()];
                        let (left, right) = raw.rsplit_once("](")?;
                        let dest = right.trim_start().trim_start_matches('<');
                        if left.contains("](") || !dest.starts_with(dest_url.as_ref()) {
                            return None;
                        }
                        let at = r.end - dest.len();
                        Some(at..at + dest_url.len())
                    })
                    .flatten();
                add(dest_url.to_string(), r.start, target);
            }
            Event::InlineHtml(_) | Event::Html(_) => {
                for block in blocks(&doc[r.clone()]) {
                    for url in block.images {
                        add(url, r.start, None);
                    }
                }
            }
            _ => {}
        }
    }
    rows
}

fn compress(note: &Path, path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let bytes = read_files(std::slice::from_ref(&path.to_path_buf()))?.remove(0);
    let kind = image::guess_format(&bytes).map_err(io::Error::other)?;
    if !matches!(kind, image::ImageFormat::Png | image::ImageFormat::Jpeg)
        || (kind == image::ImageFormat::Png && bytes.windows(4).any(|w| w == b"acTL"))
    {
        return Err(io::Error::other("仅支持静态 PNG 和 JPEG"));
    }
    let mut reader = image::ImageReader::with_format(io::Cursor::new(&bytes), kind);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(io::Error::other)?;
    let scaled = if decoded.width().max(decoded.height()) > 1600 {
        decoded.thumbnail(1600, 1600)
    } else {
        decoded
    };
    let mut out = io::Cursor::new(Vec::new());
    scaled.write_to(&mut out, kind).map_err(io::Error::other)?;
    if out.get_ref().len() >= bytes.len() {
        return Err(io::Error::other("副本没有更小，保留原链接"));
    }
    Ok(stage_images(note, &[out.into_inner()])?.remove(0))
}
impl Editor {
    pub(crate) fn shrink_copy(&mut self, entry: Entry, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(note), Some(path), Some(target)) = (self.path.clone(), entry.path, entry.target)
        else {
            return;
        };
        let buffer = self.buffer_id.clone();
        let before = self.snapshot(cx);
        if before.get(target.clone()) != Some(&entry.url) {
            return;
        }
        self.message = "正在压缩图片副本…".into();
        cx.notify();
        cx.spawn_in(w, async move |owner, cx| {
            let origin = note.clone();
            let result = cx
                .background_executor()
                .spawn(async move { compress(&origin, &path) })
                .await;
            let _ = owner.update_in(cx, |s, w, cx| {
                if s.pending
                    || s.raw
                    || !s.buffer_id.same(&buffer)
                    || s.path.as_ref() != Some(&note)
                    || s.snapshot(cx) != before
                    || s.live.as_ref().is_some_and(|l| l.marked.is_some())
                {
                    s.message = "文档已变化，未替换图片".into();
                } else {
                    match result.and_then(|f| f.keep().map_err(|e| e.error)) {
                        Ok((_, p)) => {
                            s.splice_doc(
                                target,
                                &format!("assets/{}", workspace::label(&p)),
                                w,
                                cx,
                            );
                            s.message = "已引用压缩副本，原图保留 · 可撤销".into();
                        }
                        Err(e) => s.message = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn scan_and_shrink_without_overwriting() {
        let tmp = tempfile::tempdir().unwrap();
        let note = tmp.path().join("demo.md");
        let src = tmp.path().join("photo.png");
        image::RgbaImage::new(2000, 800).save(&src).unwrap();
        let original = fs::read(&src).unwrap();
        let doc = "![photo.png](photo.png)\n\n![](missing.png)\n\n![](https://example.org/a.jpg)\n\n`![](not.png)`";
        let found = scan(doc, Some(&note));
        assert!(scan("$![](photo.png)$\n\n$$![](photo.png)$$", Some(&note)).is_empty());
        assert_eq!(found.len(), 3);
        assert_eq!(&doc[found[0].target.clone().unwrap()], "photo.png");
        assert!(found[0].target.clone().unwrap().start > 10);
        assert!(found[1].detail.contains("失效"));
        assert!(found[2].detail.contains("远程"));
        let file = compress(&note, &src).unwrap();
        assert_eq!(image::image_dimensions(file.path()).unwrap(), (1600, 640));
        assert_eq!(fs::read(&src).unwrap(), original);
        assert!(!note.exists());
        let (_, copy) = file.keep().unwrap();
        let mut updated = doc.to_owned();
        updated.replace_range(
            found[0].target.clone().unwrap(),
            &format!("assets/{}", workspace::label(&copy)),
        );
        let mut edits = crate::history::History::default();
        edits.observe(doc, &updated);
        fs::write(&note, &updated).unwrap();
        let reopened = fs::read_to_string(&note).unwrap();
        assert_eq!(scan(&reopened, Some(&note))[0].path.as_ref(), Some(&copy));
        assert!(compress(&note, &tmp.path().join("missing.png")).is_err());
        assert_eq!(fs::read_to_string(&note).unwrap(), reopened);
        let (restored, _) = edits.step(false, &reopened).unwrap();
        assert_eq!(restored, doc);
        assert_eq!(edits.step(true, &restored).unwrap().0, updated);
        assert_eq!(fs::read(src).unwrap(), original);
    }
}
