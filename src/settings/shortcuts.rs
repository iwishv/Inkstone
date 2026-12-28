use super::*;

#[cfg(test)]
mod tests {
    use super::{KEYS, Keystroke, chord, line_format, settings::Values, validate};
    #[test]
    fn conflict_and_defaults() {
        let v = Values::default();
        for (i, b) in KEYS.iter().enumerate() {
            assert_eq!(chord(&Keystroke::parse(b.default).unwrap()), b.default);
            assert!(validate(b.default, i, &v).is_ok(), "{}", b.default);
        }
        for k in [
            KEYS[7].default,
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            "x",
        ] {
            assert!(validate(k, 0, &v).is_err());
        }
    }
    #[test]
    fn platform_shortcuts() {
        let v = Values::default();
        let key = chord(&Keystroke::parse("secondary-1").unwrap());
        assert_eq!(KEYS[0].key(&v), key);
        assert_eq!(
            super::display(&key),
            if cfg!(target_os = "macos") {
                "⌘1"
            } else {
                "Ctrl+1"
            }
        );
        for k in [
            "secondary-shift-p",
            "secondary-s",
            "secondary-shift-i",
            "secondary-alt-f",
        ] {
            assert!(validate(&chord(&Keystroke::parse(k).unwrap()), 0, &v).is_err());
        }
    }
    #[test]
    fn multiline_roundtrip() {
        let s = "中文\r\n🌱\r\n\r\n尾";
        let (t, r) = line_format(s, 0.."中文\r\n🌱".len(), "1. ");
        assert_eq!(t, "1. 中文\r\n2. 🌱\r\n\r\n尾");
        assert_eq!(line_format(&t, r, "1. ").0, s);
        let (t, r) = line_format("标题", 0..6, "# ");
        assert_eq!(&t[r.clone()], "标题");
        assert_eq!(line_format(&t, r, "## "), ("## 标题".into(), 3..9));
        assert_eq!(line_format("", 0..0, "# "), ("# ".into(), 2..2));
    }
}

#[derive(Clone, Copy)]
enum Format {
    Rewrite,
    Inline(&'static str),
    Line(&'static str),
}

pub(crate) struct Binding {
    pub id: &'static str,
    pub label: &'static str,
    pub default: &'static str,
    op: Format,
}
use Format::{Inline, Line};
macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}
pub(crate) const KEYS: &[Binding] = &[
    Binding {
        id: "h1",
        label: "一级标题",
        default: primary!("1"),
        op: Line("# "),
    },
    Binding {
        id: "h2",
        label: "二级标题",
        default: primary!("2"),
        op: Line("## "),
    },
    Binding {
        id: "h3",
        label: "三级标题",
        default: primary!("3"),
        op: Line("### "),
    },
    Binding {
        id: "h4",
        label: "四级标题",
        default: primary!("4"),
        op: Line("#### "),
    },
    Binding {
        id: "h5",
        label: "五级标题",
        default: primary!("5"),
        op: Line("##### "),
    },
    Binding {
        id: "h6",
        label: "六级标题",
        default: primary!("6"),
        op: Line("###### "),
    },
    Binding {
        id: "paragraph",
        label: "正文",
        default: primary!("shift-0"),
        op: Line(""),
    },
    Binding {
        id: "bold",
        label: "加粗",
        default: primary!("b"),
        op: Inline("**"),
    },
    Binding {
        id: "italic",
        label: "斜体",
        default: primary!("i"),
        op: Inline("*"),
    },
    Binding {
        id: "strike",
        label: "删除线",
        default: primary!("shift-x"),
        op: Inline("~~"),
    },
    Binding {
        id: "code",
        label: "行内代码",
        default: primary!("shift-c"),
        op: Inline("`"),
    },
    Binding {
        id: "link",
        label: "链接",
        default: if cfg!(target_os = "macos") {
            "alt-cmd-k"
        } else {
            "ctrl-alt-k"
        },
        op: Inline("["),
    },
    Binding {
        id: "math",
        label: "行内公式",
        default: primary!("shift-m"),
        op: Inline("$"),
    },
    Binding {
        id: "quote",
        label: "引用",
        default: primary!("shift-u"),
        op: Line("> "),
    },
    Binding {
        id: "bullets",
        label: "无序列表",
        default: primary!("shift-8"),
        op: Line("- "),
    },
    Binding {
        id: "numbers",
        label: "有序列表",
        default: primary!("shift-7"),
        op: Line("1. "),
    },
    Binding {
        id: "task",
        label: "任务列表",
        default: primary!("shift-9"),
        op: Line("- [ ] "),
    },
    Binding {
        id: "inline-ai",
        label: "AI 行内改写",
        default: primary!("k"),
        op: Format::Rewrite,
    },
];

impl Binding {
    pub fn key<'a>(&self, v: &'a settings::Values) -> &'a str {
        v.shortcuts
            .get(self.id)
            .map(String::as_str)
            .unwrap_or(self.default)
    }
}

pub fn chord(k: &Keystroke) -> String {
    let mut k = k.clone();
    k.key.make_ascii_lowercase();
    if k.modifiers.shift
        && k.key.len() == 1
        && let Some(i) = ")!@#$%^&*(".find(&k.key)
    {
        k.key = i.to_string();
    }
    k.unparse()
}

pub fn display(key: &str) -> String {
    if !cfg!(target_os = "macos") {
        return key
            .split('-')
            .map(|part| match part {
                "ctrl" => "Ctrl".into(),
                "alt" => "Alt".into(),
                "shift" => "Shift".into(),
                other => other.to_uppercase(),
            })
            .collect::<Vec<String>>()
            .join("+");
    }
    key.replace("ctrl-", "⌃")
        .replace("alt-", "⌥")
        .replace("cmd-", "⌘")
        .replace("shift-", "⇧")
        .to_uppercase()
}

pub fn validate(key: &str, index: usize, v: &settings::Values) -> Result<(), String> {
    let k = Keystroke::parse(key).map_err(|_| "无法识别该组合")?;
    if !(k.modifiers.secondary() || k.modifiers.control)
        || (!cfg!(target_os = "macos") && k.modifiers.platform)
        || k.modifiers.function
        || k.key.len() != 1
        || !k.key.as_bytes()[0].is_ascii_alphanumeric()
    {
        return Err(if cfg!(target_os = "macos") {
            "请按 ⌘ 或 ⌃ 搭配字母或数字"
        } else {
            "请按 Ctrl 搭配字母或数字"
        }
        .into());
    }
    let reserved = if cfg!(target_os = "macos") {
        key.to_owned()
    } else {
        key.replacen("ctrl-alt-", "alt-cmd-", 1)
            .replacen("ctrl-", "cmd-", 1)
    };
    if matches!(
        reserved.as_str(),
        "cmd-0"
            | "cmd-q"
            | "cmd-j"
            | "cmd-l"
            | "cmd-shift-i"
            | "cmd-w"
            | "cmd-t"
            | "cmd-shift-t"
            | "cmd-shift-r"
            | "cmd-s"
            | "cmd-o"
            | "cmd-shift-o"
            | "cmd-shift-b"
            | "cmd-f"
            | "cmd-shift-f"
            | "cmd-p"
            | "cmd-shift-p"
            | "cmd-shift-k"
            | "cmd-shift-h"
            | "alt-cmd-f"
            | "cmd-g"
            | "cmd-shift-g"
            | "cmd-shift-l"
            | "cmd-e"
            | "cmd-z"
            | "cmd-shift-z"
            | "cmd-x"
            | "cmd-c"
            | "cmd-v"
            | "cmd-a"
            | "cmd-h"
            | "cmd-m"
            | "alt-cmd-h"
            | "cmd-shift-v"
            | "ctrl-cmd-f"
            | "cmd-shift-3"
            | "cmd-shift-4"
            | "cmd-shift-5"
    ) {
        return Err("此组合已由系统或墨页占用".into());
    }
    if let Some((_, other)) = KEYS
        .iter()
        .enumerate()
        .find(|(i, b)| *i != index && b.key(v) == key)
    {
        return Err(format!("已用于「{}」，请换一个组合", other.label));
    }
    Ok(())
}

pub(crate) fn prefix_range(line: &str) -> Range<usize> {
    static PREFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^([ \t]*)(?:#{1,6}(?:[ \t]+|$)|>[ \t]?|[-+*][ \t]+(?:\[[ xX]\][ \t]+)?|[0-9]{1,9}[.)][ \t]+)").unwrap()
    });
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    indent..PREFIX.find(line).map_or(indent, |m| m.end())
}

fn line_format(text: &str, r: Range<usize>, mark: &str) -> (String, Range<usize>) {
    let from = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
    let last = if !r.is_empty() && text[..r.end].ends_with('\n') {
        r.end - 1
    } else {
        r.end
    };
    let to = text[last..].find('\n').map_or(text.len(), |n| last + n);
    let mut edits = vec![];
    let mut offset = from;
    for s in text[from..to].split('\n') {
        let line = s.trim_end_matches('\r');
        if from == to || !line.trim().is_empty() || r.is_empty() {
            let prefix = prefix_range(line);
            let current = &line[prefix.clone()];
            let same = match mark {
                "1. " => current.starts_with(|c: char| c.is_ascii_digit()),
                "- " => matches!(current.trim(), "-" | "+" | "*"),
                "- [ ] " => current.contains('['),
                _ => current == mark,
            };
            edits.push((offset + prefix.start..offset + prefix.end, same));
        }
        offset += s.len() + 1;
    }
    let remove = edits.iter().all(|(_, same)| *same);
    let mut next = text.to_owned();
    let mut selection = r;
    for (i, (range, same)) in edits.into_iter().enumerate().rev() {
        if same && !remove {
            continue;
        }
        let number;
        let new = if remove {
            ""
        } else if mark == "1. " {
            number = format!("{}. ", i + 1);
            &number
        } else {
            mark
        };
        let map = |p: usize| {
            if p < range.start {
                p
            } else {
                p.max(range.end) - range.len() + new.len()
            }
        };
        selection = map(selection.start)..map(selection.end);
        next.replace_range(range, new);
    }
    (next, selection)
}

impl Editor {
    pub(crate) fn format_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending
            || (!k.modifiers.platform && !k.modifiers.control)
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            return false;
        }
        let key = chord(k);
        let values = &self.settings.values;
        // Prefer existing user bindings over a newly introduced default.
        let Some(binding) = KEYS
            .iter()
            .filter(|b| b.key(values) == key)
            .max_by_key(|b| values.shortcuts.contains_key(b.id))
        else {
            return false;
        };
        self.run_format(binding, w, cx)
    }
    pub(crate) fn run_format(
        &mut self,
        binding: &Binding,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return false;
        }
        match binding.op {
            Format::Rewrite => self.toggle_ai(true, true, w, cx),
            Inline(mark) => self.format_selection(mark, w, cx),
            Line(mark) => {
                let Some(r) = self.selection_range() else {
                    return false;
                };
                if self.live.as_ref().is_some_and(|l| l.cell) {
                    return false;
                }
                let old = self.snapshot(cx);
                let (next, sel) = line_format(&old, r, mark);
                if next != old {
                    self.history.observe(&old, &next);
                    self.restore_doc(next, sel.end, w, cx);
                    if !sel.is_empty() {
                        let local = self.live.as_ref().map(|_| self.range());
                        if let Some(range) = local
                            && sel.start >= range.start
                            && sel.end <= range.end
                        {
                            self.live
                                .as_mut()
                                .unwrap()
                                .select(sel.start - range.start..sel.end - range.start);
                        } else {
                            self.span = Some((sel.start, sel.end));
                        }
                    }
                }
            }
        }
        true
    }
}
