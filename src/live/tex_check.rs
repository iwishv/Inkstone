use super::Live;

// Only inspect TeX regions recognized by the Markdown parser. Ignore comments
// and escaped control symbols, including literal braces and doubled slashes.
fn check(src: &str) -> Option<String> {
    let mut braces = 0usize;
    let mut env = Vec::new();
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '%' => rest = rest.split_once('\n').map_or("", |(_, s)| s),
            '{' => braces += 1,
            '}' if braces == 0 => return Some("多了一个右花括号 }".into()),
            '}' => braces -= 1,
            '\\' => {
                let Some(next) = rest.chars().next() else {
                    break;
                };
                if !next.is_ascii_alphabetic() {
                    rest = &rest[next.len_utf8()..];
                    continue;
                }
                let cmd = rest.split(|c: char| !c.is_ascii_alphabetic()).next()?;
                rest = &rest[cmd.len()..];
                if matches!(cmd, "begin" | "end")
                    && let Some((name, tail)) = rest
                        .trim_start()
                        .strip_prefix('{')
                        .and_then(|s| s.split_once('}'))
                    && !name.contains('{')
                {
                    if cmd == "begin" {
                        env.push(name);
                    } else if env.pop() != Some(name) {
                        return Some(format!("环境结束不匹配：\\end{{{name}}}"));
                    }
                    rest = tail;
                }
            }
            _ => {}
        }
    }
    if braces > 0 {
        return Some(format!("缺少 {braces} 个右花括号 }}"));
    }
    env.last().map(|name| format!("缺少 \\end{{{name}}}"))
}
impl Live {
    pub(super) fn formula_warning(&self) -> Option<String> {
        if self.marked.is_some() {
            return None;
        }
        self.preview
            .iter()
            .flat_map(|b| &b.math_sources)
            .find_map(|r| check(self.text().get(r.clone())?))
    }
}

#[cfg(test)]
mod tests {
    use super::check;
    #[test]
    fn escaped_and_nested() {
        assert!(check("\\begin{matrix}\\{x\\} % }\n\\frac{a}{b}\\end{matrix}").is_none());
        for bad in [
            r"\frac{x}{",
            r"y}",
            r"\begin{cases}",
            r"\begin{matrix}\end{aligned}",
        ] {
            assert!(check(bad).is_some());
        }
    }
}
