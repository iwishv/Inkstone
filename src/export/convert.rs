use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

struct Media<'a> {
    dir: &'a Path,
    note: Option<&'a Path>,
    kind: Format,
    folder: Option<tempfile::TempDir>,
    used: u64,
    count: usize,
}
impl Media<'_> {
    fn image(&mut self, url: &str) -> Result<String> {
        let note = self.note.ok_or("含图片的文档请先保存笔记")?;
        let base = note
            .parent()
            .ok_or("缺少笔记目录")?
            .canonicalize()
            .map_err(err)?;
        let path = crate::media::image_path(Some(note), url)
            .ok_or("请将远程图片保存到笔记目录后再导出")?;
        if !path.starts_with(note.parent().unwrap())
            || path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err("请使用笔记目录内的本地图片".into());
        }
        let path = path
            .canonicalize()
            .map_err(|_| format!("找不到图片：{url}"))?;
        if !path.starts_with(base) || !path.is_file() {
            return Err("仅支持笔记目录内的本地图片".into());
        }
        let size = path.metadata().map_err(err)?.len();
        self.used = self.used.saturating_add(size);
        if size > 32 << 20 || self.used > 96 << 20 {
            return Err("图片总大小超限（单张 32 MB，合计 96 MB）".into());
        }
        let bytes = fs::read(path).map_err(err)?;
        let ext = match image::guess_format(&bytes) {
            Ok(image::ImageFormat::Png) => "png",
            Ok(image::ImageFormat::Jpeg) => "jpeg",
            _ => return Err("请先将图片转换成 PNG 或 JPEG".into()),
        };
        if self.kind == Format::Word {
            return Ok(format!(
                "data:image/{ext};base64,{}",
                STANDARD.encode(bytes)
            ));
        }
        if self.folder.is_none() {
            let parent = if self.kind == Format::Tex {
                self.dir.parent().ok_or("缺少导出目录")?
            } else {
                self.dir
            };
            self.folder = Some(
                tempfile::Builder::new()
                    .prefix("figures-")
                    .tempdir_in(parent)
                    .map_err(err)?,
            );
        }
        self.count += 1;
        let folder = self.folder.as_ref().unwrap().path();
        let file = format!("image-{}.{}", self.count, ext);
        fs::write(folder.join(&file), bytes).map_err(err)?;
        Ok(format!(
            "{}/{}",
            folder.file_name().unwrap().to_string_lossy(),
            file
        ))
    }
    fn visit(&mut self, value: &mut Value) -> Result<()> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.visit(item)?;
                }
            }
            Value::Object(obj) => {
                if obj.get("t").and_then(Value::as_str) == Some("Image") {
                    let content = obj.get_mut("c").ok_or("无法读取图片")?;
                    let url = content[2][0].as_str().ok_or("缺少图片路径")?;
                    content[2][0] = Value::String(self.image(url)?);
                }
                for child in obj.values_mut() {
                    self.visit(child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
pub(super) fn stage(
    dir: &Path,
    note: Option<&Path>,
    kind: Format,
) -> Result<Option<tempfile::TempDir>> {
    let path = dir.join("note.json");
    let mut tree: Value =
        serde_json::from_slice(&fs::read(&path).map_err(err)?).map_err(|e| e.to_string())?;
    let mut media = Media {
        dir,
        note,
        kind,
        folder: None,
        used: 0,
        count: 0,
    };
    media.visit(&mut tree)?;
    fs::write(path, serde_json::to_vec(&tree).map_err(|e| e.to_string())?).map_err(err)?;
    Ok(media.folder)
}

fn page(o: &Options) -> String {
    let paper = ["a4", "a5", "us-letter", "b5"]
        .get(o.paper)
        .unwrap_or(&"a4");
    let [top, right, bottom, left] = o.margins.map(|m| m.clamp(15, 45));
    let text = |s: &str| {
        serde_json::to_string(&s.chars().filter(|c| !c.is_control()).collect::<String>()).unwrap()
    };
    let numbers = if o.numbers {
        " + h(1fr) + context counter(page).display(\"1 / 1\", both: true)"
    } else {
        ""
    };
    let head = text(&o.header);
    let foot = text(&o.footer);
    format!(
        r##"#let horizontalrule = line(length: 100%, stroke: 0.5pt + gray)
#set page(paper: "{paper}", margin: (top: {top}mm, right: {right}mm, bottom: {bottom}mm, left: {left}mm),
  header: text(size: 9pt, fill: gray, {head}),
  footer: text(size: 9pt, fill: gray, {foot}){numbers})
#set text(lang: "zh", size: 11pt, font: ("Libertinus Serif", "PingFang SC", "Noto Sans CJK SC", "Microsoft YaHei", "Songti SC"))
#set par(leading: 0.78em)
#set table(stroke: 0.5pt + luma(180), inset: 5pt)
#show raw: set text(font: ("DejaVu Sans Mono", "PingFang SC", "Noto Sans CJK SC", "Microsoft YaHei"))
#show image: it => align(center, it)
#show heading: set text(fill: rgb("#163d35"))
"##
    )
}

pub(super) fn render(dir: &Path, kind: Format, o: &Options) -> Result<()> {
    if kind == Format::Pdf
        && [o.header.as_str(), o.footer.as_str()]
            .iter()
            .any(|s| s.chars().count() > 48)
    {
        return Err("PDF 页眉或页脚过长，请控制在 48 个字符以内".into());
    }
    let mut args = vec!["--sandbox", "--from=json", "--wrap=none", "note.json", "-o"];
    match kind {
        Format::Word => args.extend(["out.docx", "--fail-if-warnings"]),
        Format::Tex => {
            let class = match o.template {
                1 => "documentclass=article",
                2 => "documentclass=ctexrep",
                _ => "documentclass=ctexart",
            };
            args.extend([
                "out.tex",
                "--standalone",
                "-V",
                class,
                "-V",
                "geometry:margin=25mm",
                "--no-highlight",
            ]);
            if o.template == 2 {
                args.push("--top-level-division=chapter");
            }
        }
        Format::Pdf => args.extend([
            "body.typ",
            "--to=typst",
            "--no-highlight",
            "--fail-if-warnings",
        ]),
    }
    run(dir, "pandoc", &args)?;
    if kind == Format::Pdf {
        let body = fs::read_to_string(dir.join("body.typ")).map_err(err)?;
        fs::write(dir.join("main.typ"), format!("{}\n{body}", page(o))).map_err(err)?;
        run(
            dir,
            "typst",
            &["compile", "--root", ".", "main.typ", "out.pdf"],
        )?;
    }
    Ok(())
}
