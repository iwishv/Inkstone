use pulldown_cmark::{Event, Options, Parser, Tag};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

// Only infer math for a standalone expression, not a document with embedded commands.
fn expression(text: &str) -> Option<(&str, Option<bool>)> {
    let t = text.trim();
    if t.len() > 16384 || t.contains(['$', '\x60', '\0']) || !t.contains('\\') {
        return None;
    }
    let (tex, mode) = if let Some(s) = t.strip_prefix(r"\[").and_then(|s| s.strip_suffix(r"\]")) {
        (s.trim(), Some(true))
    } else if let Some(s) = t.strip_prefix(r"\(").and_then(|s| s.strip_suffix(r"\)")) {
        (s.trim(), Some(false))
    } else {
        (t, None)
    };
    if tex.is_empty() || tex.lines().any(|l| l.trim().is_empty()) {
        return None;
    }
    static MATH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(?:d?frac|tfrac|sqrt|sum|prod|i{1,3}nt|oint|lim|infty|partial|nabla|cdot|times|pm|leq|geq|neq|approx|equiv|rightarrow|Rightarrow|left|right|vec|hat|bar|dot|overline|underline|mathbf|mathbb|mathcal|mathit|mathrm|boldsymbol|bm|operatorname|sin|cos|tan|log|ln|exp|alpha|beta|gamma|delta|epsilon|theta|lambda|mu|sigma|phi|pi|omega|Delta|Sigma|Omega)(?:[^A-Za-z]|$)|\\begin\{(?:aligned|align|equation|gather|cases|[pbvBV]?matrix)\*?\}").unwrap()
    });
    static NON_MATH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\(?:documentclass|usepackage|input|include|write|read|openout|newcommand|section|def)\b|\\begin\{document\}|[a-zA-Z]:\\|://").unwrap()
    });
    if NON_MATH.is_match(tex) || (mode.is_none() && !MATH.is_match(tex)) {
        return None;
    }
    let mut depth = 0usize;
    let mut chars = tex.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if chars.peek().is_some_and(char::is_ascii_alphabetic) {
                    while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                        chars.next();
                    }
                } else {
                    chars.next();
                }
            }
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            '%' | '#' => return None,
            c if depth == 0 && mode.is_none() && !c.is_ascii() && c.is_alphabetic() => return None,
            c if depth == 0 && mode.is_none() && c.is_ascii_alphabetic() => {
                let mut count = 1;
                while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                    chars.next();
                    count += 1
                }
                if count > 3 {
                    return None;
                }
            }
            _ => {}
        }
    }
    (depth == 0).then_some((tex, mode))
}

pub(super) fn wrap(text: &str, context: &str, selection: Range<usize>, nl: &str) -> Option<String> {
    let (tex, mode) = expression(text)?;
    let before = context.get(..selection.start)?;
    let after = context.get(selection.end..)?;
    if before.ends_with('$') || after.starts_with('$') || before.ends_with('\\') {
        return None;
    }
    for (event, r) in Parser::new_ext(context, Options::ENABLE_MATH).into_offset_iter() {
        if r.start < selection.end
            && selection.start < r.end
            && matches!(
                event,
                Event::Code(_)
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
                    | Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. })
            )
        {
            return None;
        }
    }
    let blank = before.trim().is_empty() && after.trim().is_empty();
    if mode.unwrap_or(blank) && blank {
        let body = tex.replace("\r\n", "\n").replace('\n', nl);
        Some(["$$", &body, "$$"].join(nl))
    } else if !tex.contains('\n') && mode != Some(true) && !tex.starts_with(r"\begin{") {
        Some(["$", tex, "$"].concat())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;
    #[test]
    fn pasted_math() {
        let tex = r"\mathcal{L}_{TV}(\mathbf{P})=\frac{1}{|C|n^2}\sum_{c,i,j}\left(\|\mathbf{P}_{c}^{i,j}-\mathbf{P}_{c}^{i-1,j}\|_2^2+\|\mathbf{P}_{c}^{i,j}-\mathbf{P}_{c}^{i,j-1}\|_2^2\right)";
        for nl in ["\n", "\r\n"] {
            let value = wrap(tex, "", 0..0, nl).unwrap();
            let parsed = crate::document::blocks(&value);
            assert!(parsed[0].formula);
            assert_eq!(parsed[0].maths[0].1, tex);
            assert!(parsed[0].maths[0].2);
        }
        assert_eq!(
            wrap(r"\frac{a}{b}", "有", 3..3, "\n").unwrap(),
            r"$\frac{a}{b}$"
        );
        assert_eq!(wrap(r"\(x^2\)", "", 0..0, "\n").unwrap(), "$x^2$");
        assert_eq!(
            wrap(r"\[x^2\]", "", 0..0, "\r\n").unwrap(),
            "$$\r\nx^2\r\n$$"
        );
    }
    #[test]
    fn live_preview_and_undo() {
        let mut live = super::super::Live::new(String::new());
        let original = r"\sum_{i=1}^n i";
        let value = wrap(original, live.text(), live.selection(), "\n").unwrap();
        live.insert(None, &value, false, None);
        assert_eq!(live.preview[0].maths[0].1, original);
        let mut history = crate::history::History::default();
        history.observe("", live.text());
        assert_eq!(history.step(false, live.text()).unwrap().0, "");
    }
    #[test]
    fn keep_verbatim() {
        for t in [
            r"$\frac{1}{2}$",
            r"$$x$$",
            r"请看 \sqrt{x}",
            r"Example \sqrt{x}",
            r"C:\sum\data",
            r"\sqrt{",
            r"\input{a}\frac{1}{2}",
            "plain text",
        ] {
            assert!(wrap(t, "", 0..0, "\n").is_none(), "{t}");
        }
        for doc in ["$x$", "\x60x\x60", "~~~\nx\n~~~"] {
            let at = doc.find('x').unwrap();
            assert!(wrap(r"\alpha", doc, at..at, "\n").is_none());
        }
    }
}
