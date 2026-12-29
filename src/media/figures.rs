use super::*;
use std::{cell::RefCell, collections::HashMap, sync::Arc};
enum State {
    Loading,
    Ready(Arc<RenderImage>, std::time::Instant),
    Failed(String),
}
#[derive(Default)]
pub(super) struct Figures(RefCell<HashMap<String, State>>);

pub(crate) fn trusted(url: &str) -> bool {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
        r"^https://ar5iv\.labs\.arxiv\.org/html/[0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?/assets/[-a-zA-Z0-9_./]+\.(?i:png|jpe?g|webp)$"
    ).unwrap()
    });
    url.len() <= 2048 && !url.contains("/../") && LINK.is_match(url)
}

fn fetch(url: &str) -> Result<Arc<RenderImage>, String> {
    if !trusted(url) {
        return Err("不支持该图片来源".into());
    }
    let mut curl = std::process::Command::new(crate::platform::CURL);
    curl.args([
        "-q",
        "-fsS",
        "--globoff",
        "--proto",
        "=https",
        "--max-time",
        "20",
        "--max-filesize",
        "12582912",
    ]);
    bib::system_proxy(&mut curl);
    let out = curl.arg(url).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("无法下载论文插图，请检查网络".into());
    }
    let bytes = out.stdout;
    if bytes.len() > 12 * 1024 * 1024
        || !matches!(format(&bytes).as_deref(), Ok("png" | "jpg" | "webp"))
    {
        return Err("插图过大或格式不支持".into());
    }
    let mut reader = image::ImageReader::new(io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| "插图解码失败")?;
    let mut pixels = if decoded.width() > 1800 || decoded.height() > 1500 {
        decoded.thumbnail(1800, 1500).into_rgba8()
    } else {
        decoded.into_rgba8()
    };
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
        let alpha = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
        }
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

use crate::editor::cache::IMAGES as BUDGET;
fn reserve(map: &mut HashMap<String, State>, incoming: usize, new_slot: bool) -> bool {
    if incoming > BUDGET {
        return false;
    }
    let mut used = map
        .values()
        .map(|v| match v {
            State::Ready(pic, _) => pic.as_bytes(0).map_or(0, |b| b.len()),
            _ => 0,
        })
        .sum::<usize>();
    while used + incoming > BUDGET || (new_slot && map.len() >= 128) {
        // Do not evict visible images or in-flight requests.
        let victim = map
            .iter()
            .filter_map(|(k, v)| match v {
                State::Ready(pic, last) if last.elapsed().as_secs() >= 2 => {
                    Some((*last, k.clone(), pic.as_bytes(0).map_or(0, |b| b.len())))
                }
                _ => None,
            })
            .min();
        let Some((_, key, bytes)) = victim else {
            return false;
        };
        map.remove(&key);
        used -= bytes;
    }
    true
}
impl Editor {
    pub(crate) fn clear_figures(&mut self) {
        self.media.figures = Default::default();
    }
    pub(crate) fn remote_figure(
        &self,
        url: &str,
        meta: Option<&document::ImageSize>,
        base: usize,
        source: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut map = self.media.figures.0.borrow_mut();
        let row = div()
            .w_full()
            .min_w_0()
            .flex()
            .justify_center()
            .items_center();
        match map.get_mut(url) {
            Some(State::Ready(image, last)) => {
                *last = std::time::Instant::now();
                if meta.is_some() {
                    return self.picture(
                        Self::zoomable(image.clone().into(), cx),
                        meta,
                        base,
                        source,
                        cx,
                    );
                }
                #[cfg(feature = "layout-test")]
                let row = row.on_children_prepainted(|bounds, _, _| {
                    if std::env::var_os("MOYINK_FIGURE_TEST").is_some() {
                        let size = bounds[0].size;
                        assert!(size.width > px(20.) && size.height > px(20.), "{size:?}");
                        DRAWN.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
                return row.child(
                    Self::zoomable(image.clone().into(), cx)
                        .max_w_full()
                        .max_h(px(560.))
                        .object_fit(ObjectFit::Contain),
                );
            }
            Some(State::Failed(error)) => {
                let key = url.to_owned();
                return row
                    .child(error.clone())
                    .child(button("重试").on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.media.figures.0.borrow_mut().remove(&key);
                        cx.notify();
                    })));
            }
            Some(State::Loading) => {}
            None => {
                if !reserve(&mut map, 0, true) {
                    return row.child(crate::locale::tr("本篇插图缓存已满"));
                }
                if map.values().filter(|v| matches!(v, State::Loading)).count() < 3 {
                    map.insert(url.to_owned(), State::Loading);
                    let key = url.to_owned();
                    let address = key.clone();
                    let cache = Rc::downgrade(&self.media.figures);
                    let job = cx
                        .background_executor()
                        .spawn(async move { fetch(&address) });
                    cx.spawn(async move |editor, cx| {
                        let result = job.await;
                        let _ = editor.update(cx, |_, cx| {
                            if let Some(cache) = cache.upgrade() {
                                let mut map = cache.0.borrow_mut();
                                let state = match result {
                                    Ok(pic)
                                        if reserve(
                                            &mut map,
                                            pic.as_bytes(0).map_or(0, |b| b.len()),
                                            false,
                                        ) =>
                                    {
                                        State::Ready(pic, std::time::Instant::now())
                                    }
                                    Ok(_) => State::Failed("图像缓存已满".into()),
                                    Err(e) => State::Failed(e),
                                };
                                map.insert(key, state);
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
        }
        row.min_h(px(80.))
            .text_color(ink::muted())
            .child(crate::locale::tr("正在加载图像…"))
    }
}
#[cfg(feature = "layout-test")]
static DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let sample = r#"<p align="center"><img src="https://ar5iv.labs.arxiv.org/html/2301.10241/assets/x1.png"></p>"#;
    editor.update(cx, |s, cx| {
        s.new_tab(w, cx);
        s.restore_doc(sample.into(), 0, w, cx);
        s.finish(cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for _ in 0..60 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if DRAWN.load(std::sync::atomic::Ordering::Relaxed) {
                    cx.update(|_, cx| assert_eq!(editor.read(cx).snapshot(cx), sample))
                        .unwrap();
                    eprintln!("ar5iv image laid out; original source preserved");
                    std::process::exit(0);
                }
            }
            std::process::exit(2)
        })
        .detach();
}
#[cfg(test)]
mod tests {
    use super::{Arc, BUDGET, HashMap, RenderImage, State, fetch, reserve, trusted};
    const URL: &str = "https://ar5iv.labs.arxiv.org/html/2301.10241/assets/x1.png";
    #[test]
    fn approved_assets() {
        assert!(trusted(URL));
        assert!(!trusted(&URL.replace("arxiv.org", "arxiv.org.example.com")));
        assert!(!trusted(&URL.replace("x1.png", "../x1.png")));
        assert!(!trusted(&URL.replace("https", "http")));
    }
    #[test]
    #[ignore = "uses public ar5iv images"]
    fn paper_images() {
        for name in [
            "x1.png",
            "x2.png",
            "figures/addition.png",
            "figures/multiplication.png",
        ] {
            let pic = fetch(&URL.replace("x1.png", name)).unwrap();
            assert!(!pic.as_bytes(0).unwrap().is_empty());
        }
    }
    #[test]
    fn evicts_cold_images_before_inflight_or_recent() {
        use std::time::{Duration, Instant};
        let image = Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]));
        let now = Instant::now();
        let mut map = HashMap::from([
            (
                "cold".into(),
                State::Ready(image.clone(), now - Duration::from_secs(3)),
            ),
            ("hot".into(), State::Ready(image, now)),
            ("loading".into(), State::Loading),
        ]);
        assert!(reserve(&mut map, BUDGET - 4, false));
        assert!(!map.contains_key("cold"));
        assert!(!reserve(&mut map, BUDGET, false));
        assert!(map.contains_key("hot") && map.contains_key("loading"));
    }
}
