use super::*;

pub(crate) const LANGUAGES: &[&str] = &[
    "text",
    "rust",
    "python",
    "javascript",
    "typescript",
    "go",
    "c",
    "cpp",
    "java",
    "json",
    "sql",
    "bash",
    "toml",
    "yaml",
];
pub(crate) fn language(src: &str) -> Option<(Range<usize>, &str)> {
    let line = src.lines().next()?;
    let trimmed = line.trim_start_matches(' ');
    let marker = trimmed.chars().next()?;
    if !matches!(marker, '~' | '\x60') || line.len() - trimmed.len() > 3 {
        return None;
    }
    let tail = trimmed.trim_start_matches(marker);
    if trimmed.len() - tail.len() < 3 {
        return None;
    }
    let info = tail.trim_start();
    let start = line.len() - info.len();
    let name = info.split_whitespace().next().unwrap_or("");
    Some((start..start + name.len(), name))
}
pub(crate) fn live_marks(src: &str, lang: &str) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut at = 0;
    let mut out = Vec::new();
    for (i, line) in src.split_inclusive('\n').enumerate() {
        if i > 0 {
            out.extend(
                marks(line, lang)
                    .into_iter()
                    .map(|(r, h)| (at + r.start..at + r.end, h)),
            );
        }
        at += line.len();
    }
    out
}
fn marks(line: &str, lang: &str) -> Vec<(Range<usize>, HighlightStyle)> {
    use std::sync::LazyLock;
    static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(//|#|--)|(\b[0-9]+(?:\.[0-9]+)?\b)|[a-zA-Z_]\w*"#).unwrap()
    });
    let lang = lang.to_ascii_lowercase();
    if matches!(lang.as_str(), "" | "text" | "txt" | "plaintext") {
        return vec![];
    }
    let comment = match lang.as_str() {
        "py" | "python" | "yaml" | "toml" | "shell" | "bash" | "sh" => "#",
        "sql" => "--",
        "json" => "",
        _ => "//",
    };
    let mut out = vec![];
    for token in TOKEN.find_iter(line) {
        let t = token.as_str();
        let stop = t == comment;
        let (light, dark) = if stop {
            (0x607d71, 0x99b4aa)
        } else if t.starts_with(['"', '\'']) {
            (0x16704b, 0x8ee0b4)
        } else if t.as_bytes()[0].is_ascii_digit() {
            (0xb55315, 0xffb178)
        } else if matches!(
            t.to_ascii_lowercase().as_str(),
            "let"
                | "const"
                | "fn"
                | "mut"
                | "pub"
                | "impl"
                | "use"
                | "mod"
                | "crate"
                | "enum"
                | "struct"
                | "match"
                | "self"
                | "return"
                | "def"
                | "lambda"
                | "from"
                | "import"
                | "class"
                | "async"
                | "await"
                | "try"
                | "catch"
                | "except"
                | "for"
                | "in"
                | "while"
                | "if"
                | "else"
                | "elif"
                | "break"
                | "continue"
                | "true"
                | "false"
                | "none"
                | "null"
                | "function"
                | "var"
                | "new"
                | "export"
                | "type"
                | "interface"
                | "func"
                | "package"
                | "int"
                | "void"
                | "public"
                | "static"
                | "select"
                | "as"
                | "join"
                | "where"
                | "insert"
                | "into"
                | "values"
                | "update"
                | "delete"
                | "order"
                | "by"
                | "and"
                | "or"
        ) {
            (0x7346ae, 0xcfabff)
        } else if line[token.end()..].starts_with('(') {
            (0x2262af, 0x92caff)
        } else {
            continue;
        };
        let end = if stop { line.len() } else { token.end() };
        out.push((
            token.start()..end,
            HighlightStyle {
                color: Some(rgb(if ink::dark() { dark } else { light }).into()),
                ..Default::default()
            },
        ));
        if stop {
            break;
        }
    }
    out
}

impl Editor {
    pub(crate) fn code_header(&self, source: &str, i: usize, cx: &mut Context<Self>) -> Div {
        let info = language(source);
        let lang = info.as_ref().map_or("", |v| v.1);
        let mut header = div().flex().items_center().justify_between().mb_1();
        if let Some((range, _)) = info {
            header = header.child(
                button("语言")
                    .id(("code-lang", i))
                    .text_xs()
                    .child(format!(
                        " · {} ▾",
                        if matches!(lang, "" | "text" | "txt" | "plaintext") {
                            "纯文本"
                        } else {
                            lang
                        }
                    ))
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.choose_language(i, range.clone(), w, cx)),
                    ),
            );
        } else {
            header = header.child(crate::locale::tr("纯文本"));
        }
        header = header.child(button("复制代码").id(("code-copy", i)).text_xs().on_click(
            cx.listener(move |s, _, _, cx| {
                let parsed = s
                    .live
                    .as_ref()
                    .filter(|_| s.active == Some(i))
                    .map(|l| blocks(l.text()));
                if let Some(block) = parsed
                    .as_ref()
                    .map_or_else(|| s.blocks.get(i), |v| v.first())
                    .filter(|b| b.code)
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(block.text.clone()));
                    s.message = "已复制代码".into();
                    cx.notify();
                }
            }),
        ));
        header
    }
    pub(super) fn code_view(&self, b: &Block, i: usize, cx: &mut Context<Self>) -> Div {
        let prefs = &self.settings.values;
        let source = &self.doc[b.source.clone()];
        let lang = language(source).map_or("", |(_, name)| name);
        let header = self.code_header(source, i, cx);
        let mut body = div()
            .w_full()
            .p_2()
            .bg(ink::code())
            .rounded_md()
            .child(header)
            .font_family(prefs.fonts[2].clone())
            .text_size(px(prefs.size() - 1.));
        if b.text.len() > 100_000 || b.text.lines().count() > 1500 {
            return body.child(crate::live::WholeLines(prefs.text(
                b.text.clone(),
                vec![],
                false,
                true,
            )));
        }
        for (n, line) in b.text.split('\n').enumerate() {
            let text = prefs.text(line.into(), marks(line, lang), false, true);
            body = body.child(
                div()
                    .flex()
                    .items_start()
                    .min_h(px(prefs.height(0)))
                    .child(
                        div()
                            .w(px(48.))
                            .pr_3()
                            .flex_shrink_0()
                            .text_right()
                            .text_color(ink::muted())
                            .child((n + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::live::WholeLines(text)),
                    ),
            );
        }
        body
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn code_preview_preserves_source() {
        let src = "~~~~rust linenos\r\nlet x = \"甲\"; // 注\r\n~~~~";
        let (range, lang) = super::language(src).unwrap();
        assert_eq!(lang, "rust");
        let mut new = src.to_string();
        new.replace_range(range, "python");
        assert_eq!(new, "~~~~python linenos\r\nlet x = \"甲\"; // 注\r\n~~~~");
        assert!(super::language("    缩进代码").is_none());
        assert!(super::language("~~~\ncode\n~~~").unwrap().1.is_empty());
        let line = "let x = \"甲\"; // 注";
        assert!(super::marks(line, "text").is_empty());
        assert!(super::marks(line, "").is_empty());
        let highlights = super::marks(line, "rust");
        let tokens: Vec<_> = highlights.iter().map(|(r, _)| &line[r.clone()]).collect();
        assert_eq!(tokens, ["let", "\"甲\"", "// 注"]);
    }
}
