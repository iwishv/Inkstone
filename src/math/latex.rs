use gpui::{Div, RenderImage, div, img, prelude::*, px};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use std::{io, sync::Arc};

// 10 pt TeX at 18 logical pixels per em, with two samples per logical pixel.
pub(crate) const RASTER_SCALE: f32 = 3.6;
const PREVIEW_DENSITY: f32 = 2.;
#[derive(Clone)]
pub struct Picture {
    night: Arc<std::sync::OnceLock<Arc<RenderImage>>>,
    pub image: Arc<RenderImage>,
    pub w: f32,
    pub h: f32,
}
impl Picture {
    pub fn bytes(&self) -> usize {
        self.image.as_bytes(0).map_or(0, |b| b.len())
            * (1 + usize::from(self.night.get().is_some()))
    }
    fn themed(&self) -> Arc<RenderImage> {
        if !crate::ink::dark() {
            return self.image.clone();
        }
        self.night
            .get_or_init(|| {
                let size = self.image.size(0);
                let mut data = self.image.as_bytes(0).unwrap().to_vec();
                // Quartz supplies premultiplied BGRA, so invert within the alpha channel.
                for pixel in data.chunks_exact_mut(4) {
                    let alpha = pixel[3];
                    for c in &mut pixel[..3] {
                        *c = alpha.saturating_sub(*c);
                    }
                }
                let buffer =
                    image::RgbaImage::from_raw(size.width.into(), size.height.into(), data)
                        .unwrap();
                Arc::new(RenderImage::new([image::Frame::new(buffer)]))
            })
            .clone()
    }
    pub fn draw(&self, id: usize, display: bool, body_size: f32) -> Div {
        // Resizing text should not invalidate or recompile cached formulas.
        let scale = body_size / 17.;
        let width = px(self.w * scale);
        let h = px(self.h * scale);
        let inner = img(self.themed()).flex_shrink_0().w(width).h(h);
        if !display {
            return div().flex_shrink_0().child(inner);
        }
        div().w_full().py_2().child(
            div()
                .id(("formula", id))
                .w_full()
                .overflow_x_scroll()
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .w_full()
                        .min_w(width)
                        .child(inner),
                ),
        )
    }
}
#[cfg(target_os = "macos")]
fn resources() -> io::Result<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe()?;
    let bin = exe.parent().unwrap();
    if bin.file_name().is_some_and(|v| v == "MacOS") {
        Ok((
            bin.join("tectonic"),
            bin.parent().unwrap().join("Resources/tex-cache"),
        ))
    } else {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        Ok((root.join("tectonic"), root.join("tex-cache")))
    }
}
#[cfg(not(target_os = "macos"))]
fn resources() -> io::Result<(PathBuf, PathBuf)> {
    let bin = std::env::current_exe()?;
    let dir = bin.parent().ok_or(io::ErrorKind::NotFound)?;
    let engine = crate::platform::runtime_var("TECTONIC")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dir.join(if cfg!(windows) {
                "tectonic.exe"
            } else {
                "tectonic"
            })
        });
    let cache = crate::platform::runtime_var("TEX_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("tex-cache"));
    if !engine.is_absolute() || !cache.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((engine, cache))
}
fn source(tex: &str, display: bool) -> String {
    let tex = tex.trim();
    let style = if display {
        r"\displaystyle"
    } else {
        r"\textstyle"
    };
    let expression = if [
        r"\begin{align",
        r"\begin{equation",
        r"\begin{gather",
        r"\begin{multline",
    ]
    .iter()
    .any(|e| tex.starts_with(e))
        && !tex.starts_with(r"\begin{aligned")
        && !tex.starts_with(r"\begin{gathered")
    {
        format!("\\begin{{minipage}}{{34em}}\n{tex}\n\\end{{minipage}}")
    } else {
        format!("$ {style} {tex}\n$")
    };
    include_str!("../../assets/latex/preamble.tex").to_string()
        + "\n"
        + &expression
        + "\n\\end{document}\n"
}
pub fn render(tex: &str, display: bool) -> io::Result<Picture> {
    if tex.len() > 16384 || tex.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (bin, cache) = resources()?;
    let bin = bin.canonicalize()?;
    let cache = cache.canonicalize()?;
    let dir = tempfile::Builder::new().prefix("moyink-math-").tempdir()?;
    let work = dir.path().canonicalize()?;
    fs::write(work.join("math.tex"), source(tex, display))?;
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        for (name, path) in [("WORK", &work), ("ENGINE", &bin), ("CACHE", &cache)] {
            cmd.arg("-D").arg(format!("{name}={}", path.display()));
        }
        cmd.arg("-p").arg(include_str!("latex.sb")).arg(&bin);
        cmd
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = Command::new(&bin);
    cmd.args(["--untrusted", "--only-cached", "-r", "0", "math.tex"])
        .current_dir(&work)
        .env_clear()
        .env("HOME", &work)
        .env("TMPDIR", &work)
        .env("TECTONIC_CACHE_DIR", cache)
        .env("TEMP", &work)
        .env("TMP", &work)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    #[cfg(unix)]
    cmd.env("PATH", "/usr/bin:/bin");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        for name in ["SystemRoot", "WINDIR", "LOCALAPPDATA", "APPDATA"] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
    }
    if !cfg!(test) {
        cmd.stderr(Stdio::null());
    }
    // Only async-signal-safe system calls between fork and exec.
    #[cfg(unix)]
    unsafe {
        cmd.pre_exec(|| {
            for (kind, amount) in [
                (libc::RLIMIT_CPU, 6),
                (libc::RLIMIT_FSIZE, 16 * 1024 * 1024),
            ] {
                if libc::setrlimit(
                    kind,
                    &libc::rlimit {
                        rlim_cur: amount,
                        rlim_max: amount,
                    },
                ) != 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(io::Error::other("LaTeX compilation failed"));
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(12) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let output = work.join("math.pdf");
    if fs::symlink_metadata(&output)?.len() > 16 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = fs::read(output)?;
    #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
    let pixels = crate::pdf::raster(&bytes).ok_or(io::ErrorKind::InvalidData)?;
    #[cfg(any(not(target_os = "macos"), feature = "portable-pdf"))]
    let pixels = crate::research::engine::raster(bytes).map_err(io::Error::other)?;
    Ok(Picture {
        night: Default::default(),
        w: pixels.width() as f32 / PREVIEW_DENSITY,
        h: pixels.height() as f32 / PREVIEW_DENSITY,
        image: Arc::new(RenderImage::new([image::Frame::new(pixels)])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the local offline bundle and PDF rasterizer"]
    fn offline_math() {
        for (tex, display) in [
            (
                r"\mathcal{L}_{TV}(\mathbf{P})=\frac{1}{|C|n^2}\sum_{c,i,j}\left(\|\mathbf{P}_{c}^{i,j}-\mathbf{P}_{c}^{i-1,j}\|_2^2+\|\mathbf{P}_{c}^{i,j}-\mathbf{P}_{c}^{i,j-1}\|_2^2\right)",
                true,
            ),
            (
                r"\mathbf{V}_t=\sum_{i=1}^{R_t} f(t)_i\cdot\hat{\mathbf{V}}_i\quad\text{(2)}",
                true,
            ),
            (
                r"\begin{pmatrix}a&b\\c&d\end{pmatrix}\frac{1}{\sqrt{2}}",
                true,
            ),
            (r"\begin{aligned}a&=b+c\\d&=e\end{aligned}", true),
            (r"\begin{align*}f(x)&=x^2\\f'(x)&=2x\end{align*}", true),
            (r"\mathbb{R}^{3}\times\mathcal{X}", false),
            (r"E=mc^2", true),
        ] {
            let picture = render(tex, display).unwrap_or_else(|e| panic!("{tex}: {e}"));
            let mut cache = crate::math::cache::Cache::default();
            let key = (tex.to_owned(), display);
            assert!(cache.insert(key.clone(), Some(picture.clone()), &Default::default()));
            let reused = cache.lookup(&key).unwrap().as_ref().unwrap();
            assert!(Arc::ptr_eq(&picture.image, &reused.image));
            assert_eq!(cache.hits, 1);
            assert!(cache.lookup(&(tex.to_owned(), !display)).is_none());
            assert!(picture.w > 4. && picture.h > 4.);
            assert!(
                picture
                    .image
                    .as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .any(|px| px[3] > 80)
            );
            if tex.starts_with(r"\mathcal{L}") {
                // Verify actual ink bounds, not just the size of the transparent canvas.
                let width: u32 = picture.image.size(0).width.into();
                let (mut left, mut right) = (width, 0);
                for (i, px) in picture
                    .image
                    .as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .enumerate()
                {
                    if px[3] > 80 {
                        let x = i as u32 % width;
                        left = left.min(x);
                        right = right.max(x);
                    }
                }
                let ink = (right + 1 - left) as f32;
                println!("formula ink {} px, canvas {} px at 2x", ink, width);
                assert!(ink > 0.9 * width as f32 && ink > 800.);
            }
            println!("{} x {}: {tex}", picture.w, picture.h);
        }
        assert!(render(r"\unknowncommand{}", true).is_err());
    }
}
