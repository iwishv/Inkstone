use super::*;
use std::collections::BTreeMap;
use std::fs;
mod styles;
pub(crate) use styles::Style;
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
#[serde(untagged)]
pub(crate) enum Record {
    Legacy(String),
    Full {
        summary: String,
        kind: String,
        fields: BTreeMap<String, String>,
    },
}
impl Record {
    pub(crate) fn summary(&self) -> &str {
        match self {
            Self::Legacy(v) | Self::Full { summary: v, .. } => v,
        }
    }
}
impl From<&str> for Record {
    fn from(s: &str) -> Self {
        Self::Legacy(s.into())
    }
}
pub(crate) type Library = BTreeMap<String, Record>;
fn path() -> Option<PathBuf> {
    if cfg!(feature = "layout-test") {
        return None;
    }
    crate::platform::data_path("references.json")
}
pub(crate) fn load() -> Library {
    path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || "_:.-+/".contains(c))
}
// Split at top-level field separators only, preserving braces inside titles.
fn fields(s: &str) -> Vec<&str> {
    let (mut depth, mut quoted, mut escape, mut at) = (0usize, false, false, 0);
    let mut out = Vec::new();
    for (i, c) in s.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        match c {
            '\\' => escape = true,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '"' if depth == 0 => quoted = !quoted,
            ',' if depth == 0 && !quoted => {
                out.push(s[at..i].trim());
                at = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[at..].trim());
    out
}
fn parse(s: &str) -> Library {
    let mut entries = Library::new();
    let re = regex::Regex::new(r"(?m)^\s*@([a-zA-Z]+)\s*[\{(]").unwrap();
    let starts: Vec<_> = re.captures_iter(s).collect();
    for (i, m) in starts.iter().enumerate() {
        if matches!(
            m[1].to_lowercase().as_str(),
            "comment" | "string" | "preamble"
        ) {
            continue;
        }
        let end = starts
            .get(i + 1)
            .map_or(s.len(), |n| n.get(0).unwrap().start());
        let chunk = &s[m.get(0).unwrap().end()..end];
        let Some(k) = chunk.rfind(['}', ')']) else {
            continue;
        };
        let parts = fields(&chunk[..k]);
        let key = parts[0];
        if !valid_key(key) {
            continue;
        }
        let mut map = BTreeMap::new();
        for f in parts.iter().skip(1) {
            if let Some((name, value)) = f.split_once('=') {
                let value = value
                    .trim()
                    .trim_matches(['"', '{', '}'])
                    .replace(['{', '}'], "")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                map.insert(name.trim().to_lowercase(), value);
            }
        }
        if !map.contains_key("title") {
            continue;
        }
        let mut line = ["author", "title", "journal", "booktitle", "year"]
            .iter()
            .filter_map(|k| map.get(*k))
            .cloned()
            .collect::<Vec<_>>()
            .join(". ");
        if let Some(doi) = map.get("doi") {
            line.push_str(&format!(". https://doi.org/{doi}"));
        }
        entries.insert(
            key.to_owned(),
            Record::Full {
                summary: line,
                kind: m[1].to_lowercase(),
                fields: map,
            },
        );
    }
    entries
}
pub(crate) fn system_proxy(curl: &mut std::process::Command) {
    #[cfg(not(target_os = "macos"))]
    let _ = curl;
    // GUI apps do not normally inherit the shell's HTTPS_PROXY.
    #[cfg(target_os = "macos")]
    if let Ok(info) = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
    {
        let config = String::from_utf8_lossy(&info.stdout);
        let fields: BTreeMap<_, _> = config
            .lines()
            .filter_map(|l| l.trim().split_once(" : "))
            .collect();
        if fields.get("HTTPSEnable") == Some(&"1")
            && let Some(host) = fields.get("HTTPSProxy")
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
            && let Some(port) = fields.get("HTTPSPort").and_then(|v| v.parse::<u16>().ok())
        {
            curl.arg("--proxy").arg(format!("http://{host}:{port}"));
        }
    }
}
fn fetch(doi: Option<String>) -> Result<Library, String> {
    let mut curl = std::process::Command::new(platform::CURL);
    curl.args([
        "-q",
        "-fsS",
        "--max-time",
        "15",
        "--max-filesize",
        "8388608",
    ]);
    if let Some(s) = doi {
        system_proxy(&mut curl);
        let doi = s.trim().trim_start_matches("https://doi.org/");
        if !doi.starts_with("10.")
            || !doi.contains('/')
            || doi.contains(char::is_whitespace)
            || doi.len() > 300
        {
            return Err("请输入有效 DOI".into());
        }
        let encoded =
            percent_encoding::utf8_percent_encode(doi, percent_encoding::NON_ALPHANUMERIC);
        curl.arg(format!(
            "https://api.crossref.org/works/{encoded}/transform/application/x-bibtex"
        ));
    } else {
        curl.args([
            "--noproxy",
            "*",
            "http://127.0.0.1:23119/api/users/0/items/top?format=bibtex&limit=100&sort=dateModified&direction=desc",
        ]);
    }
    let output = curl.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("查询失败，请检查 DOI 或 Zotero 本地 API 是否已开启".into());
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}
// These markers are part of the on-disk note format, not display names.
const BEGIN: &str = "<!-- inkstone:references -->";
const END: &str = "<!-- /inkstone:references -->";
#[cfg(test)]
fn references(text: &str, lib: &Library, nl: &str) -> Result<(Range<usize>, String), String> {
    render(text, lib, nl, Style::Original)
}
fn render(
    text: &str,
    lib: &Library,
    nl: &str,
    style: Style,
) -> Result<(Range<usize>, String), String> {
    use sha2::{Digest, Sha256};
    let existing = match (text.find(BEGIN), text.find(END)) {
        (None, None) => None,
        (Some(a), Some(b))
            if a < b && text.matches(BEGIN).count() == 1 && text.matches(END).count() == 1 =>
        {
            Some(a..b + END.len())
        }
        _ => return Err("参考文献标记不完整，未修改".into()),
    };
    let mut keys = Vec::new();
    let re = regex::Regex::new(r"\[@([^\]\s]+)\]").unwrap();
    use pulldown_cmark::{Event, Tag};
    let mut ignored = pulldown_cmark::Parser::new_ext(text, pulldown_cmark::Options::ENABLE_MATH)
        .into_offset_iter()
        .filter_map(|(ev, r)| {
            matches!(
                ev,
                Event::Code(_)
                    | Event::Start(Tag::CodeBlock(_))
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
            )
            .then_some(r)
        })
        .peekable();
    let mut seen = std::collections::HashSet::new();
    for m in re.captures_iter(text) {
        let start = m.get(0).unwrap().start();
        if existing.as_ref().is_some_and(|r| r.contains(&start)) {
            continue;
        }
        while ignored.peek().is_some_and(|r| r.end <= start) {
            ignored.next();
        }
        if ignored.peek().is_some_and(|r| r.start <= start) || text[..start].ends_with('\\') {
            continue;
        }
        if seen.insert(m[1].to_owned()) {
            keys.push(m[1].to_owned());
        }
    }
    if keys.is_empty() {
        return Err("没有找到 [@引用键]".into());
    }
    let body = styles::list(keys, lib, style)?;
    let hash = format!("{:x}", Sha256::digest(body.as_bytes()));
    let mut output =
        format!("{BEGIN}\n## 参考文献\n\n{body}<!-- inkstone:sha256 {hash} -->\n{END}");
    let range = match (text.find(BEGIN), text.find(END)) {
        (Some(i), Some(j))
            if i < j
                && text.matches(BEGIN).count() == 1
                && text.matches(END).count() == 1
                && text[i + BEGIN.len()..j]
                    .trim_start()
                    .starts_with("## 参考文献")
                && {
                    let section = text[i + BEGIN.len()..j].replace("\r\n", "\n");
                    if let Some((body, checksum)) = section.rsplit_once("<!-- inkstone:sha256 ") {
                        body.strip_prefix("\n## 参考文献\n\n").is_some_and(|body| {
                            checksum == format!("{:x} -->\n", Sha256::digest(body.as_bytes()))
                        })
                    } else {
                        section
                            .strip_prefix("\n## 参考文献\n\n")
                            .is_some_and(|body| {
                                !body.is_empty()
                                    && body.lines().all(|line| {
                                        line.strip_prefix("1. **")
                                            .and_then(|s| s.split_once("** · "))
                                            .is_some_and(|(key, value)| {
                                                lib.get(key).is_some_and(|r| r.summary() == value)
                                            })
                                    })
                            })
                    }
                } =>
        {
            i..j + END.len()
        }
        (None, None) => {
            output = format!("\n\n{output}\n");
            text.len()..text.len()
        }
        _ => return Err("参考文献标记不完整，未修改".into()),
    };
    Ok((range, output.replace('\n', nl)))
}

impl Editor {
    pub(crate) fn import_bib(
        &mut self,
        file: Option<PathBuf>,
        doi: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.message = "正在读取文献…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            if let Some(file) = file {
                if fs::metadata(&file).is_ok_and(|m| m.len() > 8388608) {
                    return Err("文献文件超过 8 MB".into());
                }
                fs::read_to_string(file)
                    .map(|s| parse(&s))
                    .map_err(|e| e.to_string())
            } else {
                fetch(doi)
            }
        });
        cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = editor.update(cx, |s, cx| {
                s.message = match result {
                    Ok(entries) if entries.is_empty() => "未找到可读的 BibTeX 记录".into(),
                    Ok(entries) => {
                        let count = entries.len();
                        s.bib.extend(entries);
                        let mut msg = format!("已导入 {count} 条文献 · 输入 @ 引用");
                        if let Some(file) = path() {
                            let _ = fs::create_dir_all(file.parent().unwrap());
                            if document::save(&file, &serde_json::to_string(&s.bib).unwrap())
                                .is_err()
                            {
                                msg.push_str(" · 仅本次有效");
                            }
                        }
                        msg
                    }
                    Err(e) => e,
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn bibliography(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.bibliography_style(Style::Original, w, cx);
    }
    pub(crate) fn bibliography_style(
        &mut self,
        style: Style,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        match render(&self.snapshot(cx), &self.bib, self.newline, style) {
            Ok((r, s)) => self.splice_doc(r, &s, w, cx),
            Err(e) => {
                self.message = e;
                cx.notify();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn anonymous_book_and_unverified_edits() {
        let lib = super::parse("@book{x,title={Atlas},year={2025}}");
        let (_, s) = super::render("[@x]", &lib, "\n", super::Style::Apa).unwrap();
        assert!(s.contains("*Atlas*. (2025)."), "{s}");
        let legacy = format!(
            "[@x]\n{}\n## 参考文献\n\n1. **x** · 人工补充\n{}",
            super::BEGIN,
            super::END
        );
        assert!(super::references(&legacy, &lib, "\n").is_err());
    }
    #[test]
    fn style_order_and_edit_protection() {
        use super::{Style, parse, render};
        let lib = parse(
            "@article{z,author={Ann Zhang},title={First},year={2020}}\n@book{a,author={Ben Allen},title={Second},year={2021}}",
        );
        let mut note = "[@z] [@a] [@z]\r\n".to_string();
        for (style, prefix) in [
            (Style::Gb, "[1] ZHANG A"),
            (Style::Ieee, "[1] A. Zhang"),
            (Style::Apa, "Allen, B."),
        ] {
            let (r, s) = render(&note, &lib, "\r\n", style).unwrap();
            assert!(s.contains(prefix), "{s}");
            assert_eq!(s.matches("First").count(), 1);
            assert_eq!(s.find("Second") < s.find("First"), style == Style::Apa);
            note.replace_range(r, &s);
            assert!(render(&note.replace("First", "手动调整"), &lib, "\r\n", style).is_err());
        }
    }
    #[test]
    fn skip_code_and_guard_user_text() {
        let lib = super::parse("@book{b,title={乙}}");
        let (_, s) = super::references("示例 `[@example]` 和 [@b]", &lib, "\n").unwrap();
        assert!(!s.contains("example"));
        let changed = format!(
            "[@b]{}",
            s.replace("## 参考文献", "## 参考文献\n\n我的内容")
        );
        assert!(super::references(&changed, &lib, "\n").is_err());
    }
    #[test]
    #[ignore = "requires public Crossref service"]
    fn public_doi() {
        let entries = super::fetch(Some("10.1038/nature12373".into())).unwrap();
        assert!(
            entries
                .values()
                .any(|s| s.summary().contains("Nanometre-scale thermometry"))
        );
    }
    #[test]
    fn bib_roundtrip() {
        let lib = super::parse(
            "@article{test,\n title={An {AI}, study}, author=\"A, B\", year=2026}\n@book{b,title={乙}}",
        );
        assert_eq!(lib["test"].summary(), "A, B. An AI, study. 2026");
        let mut text = "论文 [@b] 和 [@test] [@b]".to_string();
        let (r, s) = super::references(&text, &lib, "\n").unwrap();
        text.replace_range(r, &s);
        let (r, s) = super::references(&text, &lib, "\n").unwrap();
        assert_eq!(text[r], s);
        assert!(s.find("**b**") < s.find("**test**"));
    }
}
