pub(crate) fn snippet(template: &str, selected: &str) -> (String, usize) {
    if matches!(template, "◇^{◇}" | "◇_{◇}") {
        let mut value = if selected.is_empty() {
            String::new()
        } else {
            format!("{{{selected}}}")
        };
        value.push_str(if template.contains('^') { "^{}" } else { "_{}" });
        let at = value.len() - 1;
        return (value, at);
    }
    let mut out = String::new();
    let mut caret = None;
    let mut parts = template.split('◇');
    out.push_str(parts.next().unwrap());
    if let Some(rest) = parts.next() {
        if selected.is_empty() {
            caret = Some(out.len());
        }
        out.push_str(selected);
        out.push_str(rest);
        for part in parts {
            caret.get_or_insert(out.len());
            out.push_str(part);
        }
    } else {
        out.push_str(selected);
    }
    let pos = caret.unwrap_or(out.len());
    (out, pos)
}

#[test]
fn formula_templates_preserve_selection() {
    assert_eq!(snippet("◇^{◇}", "a+b"), ("{a+b}^{}".into(), 7));
    assert_eq!(snippet("◇_{◇}", ""), ("_{}".into(), 2));
    assert_eq!(snippet(r"\frac{◇}{◇}", "α"), (r"\frac{α}{}".into(), 10));
    assert_eq!(snippet(r"\sqrt{◇}", ""), (r"\sqrt{}".into(), 6));
    assert_eq!(snippet(r"\pi ", "x"), (r"\pi x".into(), 5));
}
