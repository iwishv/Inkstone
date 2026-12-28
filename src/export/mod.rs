mod convert;
#[cfg(test)]
mod tests;
use crate::{blocks, captions, platform};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Format {
    Pdf,
    Word,
    Tex,
}
impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "docx",
            Self::Tex => "tex",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Options {
    pub paper: usize,
    pub margins: [i32; 4],
    pub header: String,
    pub footer: String,
    pub numbers: bool,
    pub template: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            paper: 0,
            margins: [25; 4],
            header: String::new(),
            footer: String::new(),
            numbers: true,
            template: 0,
        }
    }
}
pub(crate) const PAPERS: [&str; 4] = ["A4", "A5", "Letter", "B5"];
pub(crate) const TEMPLATES: [&str; 3] = ["中文论文", "英文论文", "研究报告"];

fn tool(name: &str) -> Result<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = vec![];
    if let Some(p) = platform::runtime_var(&name.to_uppercase()) {
        candidates.push(PathBuf::from(p));
    } else {
        if let Ok(exe) = std::env::current_exe() {
            candidates.push(exe.with_file_name(&file));
        }
        if cfg!(debug_assertions) {
            candidates.push(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("target")
                    .join(&file),
            );
        }
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            candidates.push(Path::new(p).join(&file));
        }
        #[cfg(windows)]
        for key in ["ProgramFiles", "LOCALAPPDATA"] {
            if let Some(p) = std::env::var_os(key) {
                candidates.push(PathBuf::from(p).join(name).join(&file));
            }
        }
    }
    candidates
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| {
            format!(
                "未找到 {name}，请安装或设置 MOYINK_{} 绝对路径",
                name.to_uppercase()
            )
        })
}
fn run(dir: &Path, name: &str, args: &[&str]) -> Result<()> {
    let log = dir.join("conversion.log");
    let mut cmd = Command::new(tool(name)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).map_err(err)?)
        .spawn()
        .map_err(err)?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            if status.success() {
                return Ok(());
            }
            let detail = fs::read_to_string(log).unwrap_or_default();
            return Err(format!(
                "{name}：{}",
                detail
                    .lines()
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(240)
                    .collect::<String>()
            ));
        }
        if start.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("转换超时".into());
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}
fn err(e: std::io::Error) -> String {
    e.to_string()
}

// Insert captions into a copy. Only touch parsed references, never code spans.
fn manuscript(doc: &str) -> String {
    let parts = blocks(doc);
    let index = captions::Index::new(&parts, doc);
    let mut edits = vec![];
    for (i, b) in parts.iter().enumerate() {
        let mut captions = String::new();
        for item in index.at(i) {
            captions.push_str(&format!("\n\n**{}**", item.number));
        }
        if !captions.is_empty() {
            edits.push((b.source.end..b.source.end, captions));
        }
        for (range, key) in &b.ref_sources {
            if let Some(item) = index.get(key) {
                edits.push((range.clone(), item.number.clone()));
            }
        }
    }
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = doc.to_owned();
    for (r, value) in edits.into_iter().rev() {
        out.replace_range(r, &value);
    }
    out
}

pub(crate) fn write(
    doc: &str,
    note: Option<&Path>,
    path: &Path,
    format: Format,
    opts: &Options,
) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(format.ext()))
    {
        return Err(format!("请使用 .{} 扩展名", format.ext()));
    }
    if path.try_exists().map_err(err)? {
        return Err("文件已存在，请换个名称".into());
    }
    let parent = path.parent().ok_or("缺少导出目录")?;
    let tmp = tempfile::tempdir_in(parent).map_err(err)?;
    let dir = tmp.path();
    fs::write(dir.join("note.md"), manuscript(doc)).map_err(err)?;
    run(
        dir,
        "pandoc",
        &[
            "--sandbox",
            "-f",
            "commonmark_x-raw_html-raw_attribute-attributes-yaml_metadata_block-smart",
            "-t",
            "json",
            "note.md",
            "-o",
            "note.json",
        ],
    )?;
    let assets = convert::stage(dir, note, format)?;
    convert::render(dir, format, opts)?;
    let result = dir.join(format!("out.{}", format.ext()));
    if fs::metadata(&result).map_err(err)?.len() == 0 {
        return Err("导出结果为空".into());
    }
    let mut output = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
    std::io::copy(&mut fs::File::open(result).map_err(err)?, &mut output).map_err(err)?;
    output.flush().map_err(err)?;
    output.persist_noclobber(path).map_err(|e| err(e.error))?;
    // Publish TeX image files only after a successful, non-overwriting save.
    if format == Format::Tex
        && let Some(images) = assets
    {
        let _ = images.keep();
    }
    Ok(())
}
