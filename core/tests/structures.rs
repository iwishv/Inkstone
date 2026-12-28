use moyink_core::blocks;

#[test]
fn caption_names_do_not_overlap_equation_labels() {
    let doc = blocks(r"见 \eqref{ref:fig:a} 和 \ref{fig:a}。");
    let refs = &doc[0].references;
    assert_eq!(refs[0].1, "ref:fig:a");
    assert_eq!(refs[1].1, "fig:a");
}
#[test]
fn pasted_cells() {
    assert_eq!(
        moyink_core::cell_input("", "a|b\r\nx\\|y"),
        "a\\|b<br>x\\|y"
    );
    assert_eq!(moyink_core::cell_input("\\", "|"), "|");
}
#[test]
fn quoted_cells() {
    let doc = "> | a | 中文 | |\r\n> |---|---|---|\r\n> | x\\|y |   |z|\r\n> | x |\r\n";
    let b = blocks(doc);
    let fields = &b[0].fields;
    assert_eq!(fields.len(), 9);
    assert_eq!(&doc[fields[3].source.clone()], "x\\|y");
    assert!(fields[4].editable && fields[4].source.is_empty());
    assert!(!fields[8].editable);
    let mut s = doc.to_owned();
    s.replace_range(fields[1].source.clone(), "更改");
    assert_eq!(s, doc.replace("中文", "更改"));
}
#[test]
fn nested_items() {
    let doc = "1. first\n   - child\n2. [ ] other\n";
    let b = blocks(doc);
    let f = &b[0].fields;
    assert_eq!(
        f.iter().map(|v| &doc[v.source.clone()]).collect::<Vec<_>>(),
        ["first", "child", "other"]
    );
    assert_eq!(f[1].level, 1);
    assert_eq!(doc.as_bytes()[f[2].task.unwrap()], b' ');
}
