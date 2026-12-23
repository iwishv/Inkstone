use super::*;
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use pulldown_cmark::Alignment;
use pulldown_cmark::Alignment::{Center, Left, Right};

#[derive(Clone, Copy)]
enum Edit {
    Row(usize),
    Column(usize),
    RemoveRow,
    RemoveColumn,
    Align(Alignment),
}

pub(super) fn menu(
    mut menu: PopupMenu,
    editor: WeakEntity<Editor>,
    index: usize,
    row: usize,
    col: usize,
    shape: (usize, usize),
    alignment: Alignment,
) -> PopupMenu {
    use Edit::*;
    for (label, action, disabled) in [
        ("上方插入行", Row(0), false),
        ("下方插入行", Row(1), false),
        ("删除当前行", RemoveRow, shape.0 == 1),
        ("左侧插入列", Column(0), false),
        ("右侧插入列", Column(1), false),
        ("删除当前列", RemoveColumn, shape.1 == 1),
        ("本列左对齐", Align(Left), false),
        ("本列居中", Align(Center), false),
        ("本列右对齐", Align(Right), false),
    ] {
        if matches!(action, Column(0) | Align(Left)) {
            menu = menu.separator();
        }
        let weak = editor.clone();
        let checked =
            matches!(action,Align(a) if a==alignment || (alignment==Alignment::None && a==Left));
        menu = menu.item(
            PopupMenuItem::new(label)
                .disabled(disabled)
                .checked(checked)
                .on_click(move |_, w, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        if s.pending || s.tools.open || index >= s.blocks.len() {
                            return;
                        }
                        let start = s.block_start(index);
                        let text = s.snapshot(cx);
                        let parsed = blocks(&text);
                        let Some(b) = parsed.iter().find(|b| {
                            b.source.start == start && (b.rows.len(), b.align.len()) == shape
                        }) else {
                            s.message = "表格已改变，请重新右键选择".into();
                            cx.notify();
                            return;
                        };
                        match rewrite(&text, b, row, col, action, s.newline) {
                            Ok(next) => {
                                s.splice_doc(b.source.clone(), &next, w, cx);
                                s.finish(cx);
                                s.follow = false;
                                w.focus(&s.focus);
                            }
                            Err(reason) => {
                                s.message = reason.into();
                                cx.notify();
                            }
                        }
                    });
                }),
        );
    }
    menu
}

// Use the parser's source fields, not rendered text: formatting and escaped pipes must survive.
fn rewrite(
    text: &str,
    b: &Block,
    row: usize,
    col: usize,
    edit: Edit,
    nl: &str,
) -> Result<String, &'static str> {
    let mut align = b.align.clone();
    let width = align.len();
    let invalid = "表格结构不规则，请先在源码中检查列数";
    if row >= b.rows.len() || col >= width || b.fields.len() != width * b.rows.len() {
        return Err(invalid);
    }
    let raw = &text[b.source.clone()];
    let prefix = &raw[..raw.len() - raw.trim_start_matches(['>', ' ', '\t']).len()];
    if raw.lines().count() != b.rows.len() + 1 {
        return Err(invalid);
    }
    // Markdown parsers silently omit overflow cells. Never discard them on rewrite.
    for line in raw.lines() {
        let body = line.trim_start_matches(['>', ' ', '\t']).trim_end();
        let mut escaped = false;
        let mut count = 1;
        let mut trailing = false;
        for c in body.chars() {
            trailing = c == '|' && !escaped;
            if trailing {
                count += 1;
            }
            escaped = c == '\\' && !escaped;
        }
        count -= usize::from(body.starts_with('|')) + usize::from(trailing);
        if count > width {
            return Err(invalid);
        }
    }
    let mut rows: Vec<Vec<&str>> = b
        .fields
        .chunks_exact(width)
        .map(|chunk| {
            chunk
                .iter()
                .map(|f| {
                    if f.editable {
                        &text[f.source.clone()]
                    } else {
                        ""
                    }
                })
                .collect()
        })
        .collect();
    match edit {
        Edit::Row(offset) => rows.insert(row + offset, vec![""; width]),
        Edit::Column(offset) => {
            align.insert(col + offset, Alignment::None);
            for r in &mut rows {
                r.insert(col + offset, "");
            }
        }
        Edit::RemoveRow if rows.len() > 1 => {
            rows.remove(row);
        }
        Edit::RemoveColumn if width > 1 => {
            align.remove(col);
            for r in &mut rows {
                r.remove(col);
            }
        }
        Edit::Align(a) => align[col] = a,
        _ => return Err("至少保留一行一列"),
    }
    let mut lines = vec![];
    for (i, r) in rows.iter().enumerate() {
        lines.push(format!("{prefix}| {} |", r.join(" | ")));
        if i == 0 {
            let cells = align
                .iter()
                .map(|a| match a {
                    Left => ":---",
                    Center => ":---:",
                    Right => "---:",
                    Alignment::None => "---",
                })
                .collect::<Vec<_>>();
            lines.push(format!("{prefix}| {} |", cells.join(" | ")));
        }
    }
    let result = lines.join(nl);
    let parsed = blocks(&result);
    if parsed.len() != 1
        || parsed[0].align != align
        || parsed[0].rows.len() != rows.len()
        || !parsed[0]
            .fields
            .iter()
            .map(|f| &result[f.source.clone()])
            .eq(rows.iter().flatten().copied())
    {
        return Err(invalid);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{Center, Edit, blocks, rewrite};
    #[test]
    fn structural_edits() {
        let mut s = "> | 姓名 | **数据** |\r\n> |:---|---:|\r\n> | 甲 | x\\|y |".to_string();
        for op in [
            Edit::Row(1),
            Edit::Column(1),
            Edit::RemoveColumn,
            Edit::RemoveRow,
            Edit::Align(Center),
        ] {
            let b = blocks(&s);
            s = rewrite(&s, &b[0], 1, 0, op, "\r\n").unwrap();
            assert!(s.contains("**数据**") && s.contains("\r\n> |"));
            if matches!(op, Edit::Column(_)) {
                assert!(s.contains("x\\|y"));
            }
        }
        assert!(s.contains(":---:"));
    }
    #[test]
    fn protect_last_column_and_overflow() {
        for s in [
            "| a |\n|---|\n| one |",
            "| a | b |\n|---|---|\n| 1 | 2 | extra |",
        ] {
            assert!(rewrite(s, &blocks(s)[0], 0, 0, Edit::RemoveColumn, "\n").is_err());
        }
    }
}
