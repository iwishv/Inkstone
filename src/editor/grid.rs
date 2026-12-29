use super::*;
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use pulldown_cmark::Alignment;
use pulldown_cmark::Alignment::{Center, Left, Right};

#[derive(Clone, Copy)]
enum Edit<'a> {
    Merge,
    Split,
    DuplicateRow,
    DuplicateColumn,
    Move(bool, usize),
    Paste(&'a [Vec<String>]),
    Row(usize),
    Column(usize),
    RemoveRow,
    RemoveColumn,
    Align(Alignment),
}

pub(crate) fn menu(
    mut menu: PopupMenu,
    editor: WeakEntity<Editor>,
    index: usize,
    row: usize,
    col: usize,
    shape: (usize, usize),
    alignment: Alignment,
    span: usize,
) -> PopupMenu {
    use Edit::*;
    for (label, whole) in [
        ("复制当前行（制表符分隔）", false),
        ("复制表格 Markdown", true),
    ] {
        let weak = editor.clone();
        menu = menu.item(
            PopupMenuItem::new(crate::locale::tr(label)).on_click(move |_, _, cx| {
                let _ = weak.update(cx, |s, cx| {
                    if s.pending || s.raw || index >= s.blocks.len() {
                        return;
                    }
                    let start = s.block_start(index);
                    let text = s.snapshot(cx);
                    let parsed = blocks(&text);
                    let Some(b) = parsed.iter().find(|b| {
                        b.source.start == start && (b.rows.len(), b.align.len()) == shape
                    }) else {
                        return;
                    };
                    let value = if whole {
                        text[b.source.clone()].to_owned()
                    } else {
                        let Some(fields) = b.fields.get(row * shape.1..(row + 1) * shape.1) else {
                            return;
                        };
                        fields
                            .iter()
                            .map(|f| text[f.source.clone()].trim())
                            .collect::<Vec<_>>()
                            .join("\t")
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(value));
                });
            }),
        );
    }
    menu = menu.separator();
    for (label, action, disabled) in [
        ("与右侧合并", Merge, col + span >= shape.1),
        ("拆分单元格", Split, span < 2),
        ("上方插入行", Row(0), false),
        ("下方插入行", Row(1), false),
        ("在下方复制整行", DuplicateRow, false),
        ("删除当前行", RemoveRow, shape.0 == 1),
        ("左侧插入列", Column(0), false),
        ("右侧插入列", Column(1), false),
        ("在右侧复制整列", DuplicateColumn, false),
        ("删除当前列", RemoveColumn, shape.1 == 1),
        ("本列左对齐", Align(Left), false),
        ("本列居中", Align(Center), false),
        ("本列右对齐", Align(Right), false),
    ] {
        if disabled {
            continue;
        }
        if matches!(action, Row(0) | Column(0) | Align(Left)) {
            menu = menu.separator();
        }
        let weak = editor.clone();
        let checked =
            matches!(action,Align(a) if a==alignment || (alignment==Alignment::None && a==Left));
        menu = menu.item(
            PopupMenuItem::new(crate::locale::tr(label))
                .disabled(disabled)
                .checked(checked)
                .on_click(move |_, w, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        if s.pending
                            || s.live.as_ref().is_some_and(|l| l.marked.is_some())
                            || s.tools.open
                            || index >= s.blocks.len()
                        {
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
                                s.grid_state.reindex(index, col, shape.1, action);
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
    if matches!(edit, Edit::Merge | Edit::Split) {
        let p = row * width + col;
        let mut end = p + 1;
        while end < (row + 1) * width && b.joined.contains(&end) {
            end += 1;
        }
        let mut result = raw.to_owned();
        if matches!(edit, Edit::Merge) {
            if end >= (row + 1) * width || !b.fields[end].editable {
                return Err(invalid);
            }
            result.insert_str(b.fields[end].source.start - b.source.start, document::JOIN);
        } else {
            if end == p + 1 {
                return Err(invalid);
            }
            for j in (p + 1..end).rev() {
                let at = b.fields[j].source.start - b.source.start;
                result.replace_range(at - document::JOIN.len()..at, "");
            }
        }
        let checked = blocks(&result);
        if checked.len() != 1
            || checked[0].align != align
            || checked[0].rows.len() != b.rows.len()
            || !checked[0]
                .fields
                .iter()
                .map(|f| &result[f.source.clone()])
                .eq(b.fields.iter().map(|f| &text[f.source.clone()]))
        {
            return Err(invalid);
        }
        return Ok(result);
    }
    if !b.joined.is_empty() {
        return Err("请先拆分合并单元格，再调整表格结构或粘贴区域");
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
        Edit::Move(true, to) if to < width => {
            let a = align.remove(col);
            align.insert(to, a);
            for r in &mut rows {
                let cell = r.remove(col);
                r.insert(to, cell);
            }
        }
        Edit::Move(false, to) if to < rows.len() => {
            let r = rows.remove(row);
            rows.insert(to, r);
        }
        Edit::Paste(data) => {
            let cols = width.max(col + data.iter().map(Vec::len).max().unwrap_or(0));
            let height = rows.len().max(row + data.len());
            if cols.saturating_mul(height) > 50000 {
                return Err("粘贴区域过大");
            }
            align.resize(cols, Alignment::None);
            rows.resize_with(height, Vec::new);
            for r in &mut rows {
                r.resize(cols, "");
            }
            for (i, line) in data.iter().enumerate() {
                for (j, v) in line.iter().enumerate() {
                    rows[row + i][col + j] = v;
                }
            }
        }
        Edit::DuplicateRow => rows.insert(row + 1, rows[row].clone()),
        Edit::DuplicateColumn => {
            align.insert(col + 1, align[col]);
            for r in &mut rows {
                r.insert(col + 1, r[col]);
            }
        }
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
    fn width_follows_moved_column() {
        let mut state = super::GridState::default();
        state.widths.insert((4, 0), 210.);
        state.widths.insert((4, 1), 120.);
        state.reindex(4, 0, 3, Edit::Move(true, 2));
        assert_eq!(state.widths.get(&(4, 2)), Some(&210.));
        assert_eq!(state.widths.get(&(4, 0)), Some(&120.));
        assert!(!state.widths.contains_key(&(4, 1)));
    }
    #[test]
    fn merged_cells_preserve_both_sources() {
        let original = "|A|B|\r\n|---|---|\r\n| **甲** | x\\|y |";
        let merged = rewrite(original, &blocks(original)[0], 1, 0, Edit::Merge, "\r\n").unwrap();
        let b = &blocks(&merged)[0];
        assert_eq!(&merged[b.fields[3].source.clone()], "x\\|y");
        assert!(b.joined.contains(&3));
        assert!(rewrite(&merged, b, 1, 0, Edit::RemoveColumn, "\r\n").is_err());
        assert_eq!(
            rewrite(&merged, b, 1, 0, Edit::Split, "\r\n").unwrap(),
            original
        );
    }
    #[test]
    fn move_and_expand() {
        let text = "| a | b |\n| :--- | ---: |\n| c | d |\n| e | f |";
        let apply = |s: &str, edit| rewrite(s, &blocks(s)[0], 1, 0, edit, "\n").unwrap();
        let data = vec![vec!["甲".into(), "**乙**".into(), "丙".into()]];
        assert!(apply(text, Edit::DuplicateRow).contains("| c | d |\n| c | d |"));
        assert!(
            apply(text, Edit::DuplicateColumn).contains("| a | a | b |\n| :--- | :--- | ---: |")
        );
        let t = apply(text, Edit::Move(true, 1));
        assert!(t.starts_with("| b | a |\n| ---: | :--- |"));
        let t = apply(&t, Edit::Move(false, 2));
        assert!(t.ends_with("| d | c |"));
        let t = apply(&t, Edit::Paste(&data));
        assert!(t.contains("| 甲 | **乙** | 丙 |") && t.ends_with("| d | c |  |"));
    }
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
#[derive(Default)]
pub(crate) struct GridState {
    pub widths: std::collections::HashMap<(usize, usize), f32>,
    pub resizing: Option<(usize, usize, Pixels, f32)>,
}
impl GridState {
    fn reindex(&mut self, index: usize, col: usize, count: usize, edit: Edit) {
        if !matches!(
            edit,
            Edit::Move(true, _) | Edit::Column(_) | Edit::DuplicateColumn | Edit::RemoveColumn
        ) {
            return;
        }
        let mut sizes = (0..count)
            .map(|i| self.widths.remove(&(index, i)))
            .collect::<Vec<_>>();
        match edit {
            Edit::Move(true, to) => {
                let size = sizes.remove(col);
                sizes.insert(to, size);
            }
            Edit::Column(offset) => sizes.insert(col + offset, None),
            Edit::DuplicateColumn => sizes.insert(col + 1, sizes[col]),
            Edit::RemoveColumn => {
                sizes.remove(col);
            }
            _ => return,
        }
        for (i, width) in sizes.into_iter().enumerate() {
            if let Some(v) = width {
                self.widths.insert((index, i), v);
            }
        }
    }
}
#[derive(Clone)]
pub(crate) struct Handle(pub EntityId, pub usize, pub bool, pub usize);
impl Render for Handle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(ink::active())
            .p_1()
            .child(if self.2 { "移动列" } else { "移动行" })
    }
}
impl Editor {
    pub(crate) fn grid_drag(
        &mut self,
        drag: &Handle,
        index: usize,
        row: usize,
        col: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.0 != cx.entity_id() || drag.1 != index {
            return;
        }
        let to = if drag.2 { col } else { row };
        if drag.3 == to {
            return;
        }
        self.grid_edit(
            index,
            if drag.2 { row } else { drag.3 },
            if drag.2 { drag.3 } else { col },
            Edit::Move(drag.2, to),
            w,
            cx,
        );
    }
    pub(crate) fn grid_paste(
        &mut self,
        data: &[Vec<String>],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(index), Some(p)) = (
            self.active,
            self.live.as_ref().filter(|l| l.cell).and_then(|l| l.part),
        ) else {
            return false;
        };
        let width = self.blocks[index].align.len().max(1);
        self.grid_edit(index, p / width, p % width, Edit::Paste(data), w, cx);
        true
    }
    #[cfg(feature = "layout-test")]
    pub(crate) fn merge_example(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.grid_edit(0, 1, 0, Edit::Merge, w, cx);
    }
    fn grid_edit(
        &mut self,
        index: usize,
        row: usize,
        col: usize,
        action: Edit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
            || index >= self.blocks.len()
        {
            return;
        }
        let text = self.snapshot(cx);
        let parsed = blocks(&text);
        let Some(b) = parsed.get(index).filter(|b| {
            b.source.start == self.block_start(index)
                && b.align.len() == self.blocks[index].align.len()
                && b.rows.len() == self.blocks[index].rows.len()
        }) else {
            self.message = "表格已变更，请重试".into();
            cx.notify();
            return;
        };
        match rewrite(&text, b, row, col, action, self.newline) {
            Ok(next) => {
                self.grid_state.reindex(index, col, b.align.len(), action);
                self.splice_doc(b.source.clone(), &next, w, cx);
                self.finish(cx);
                self.follow = false;
                w.focus(&self.focus);
            }
            Err(e) => {
                self.message = e.into();
                cx.notify();
            }
        }
    }
}
