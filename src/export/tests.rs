use super::*;
#[test]
fn export_resolves_both_same_header_tables() {
    let table = "| 方法 | 得分 |\n|---|---|\n| A | 42 |";
    let doc = format!("{table}\n\n{table}");
    let idx = captions::Index::new(&blocks(&doc), &doc);
    let refs = format!(
        r"见 \ref{{{}}} 和 \ref{{{}}}。",
        idx.entries[0].key, idx.entries[1].key
    );
    assert!(manuscript(&format!("{doc}\n\n{refs}")).contains("见 表 1 和 表 2。"));
}
#[test]
fn renumber_preserves_targets_and_code() {
    let doc = "<!-- fig:cat -->\n![猫](cat.png)\n\n<!-- tab:data -->\n| A | B |\n|---|---|\n| 1 | 2 |\n\n见 \\ref{fig:cat} 和 \\ref{tab:data}。\n\n`\\ref{fig:cat}`";
    let changed = format!("![狗](dog.png)\n\n{doc}");
    let idx = captions::Index::new(&blocks(&changed), &changed);
    assert_eq!(idx.get("fig:cat").unwrap().number, "图 2");
    assert!(manuscript(doc).contains("见 图 1 和 表 1。"));
    let export = manuscript(&changed);
    assert!(export.contains("见 图 2 和 表 1。"), "{export}");
    assert!(export.ends_with("`\\ref{fig:cat}`"));
}
#[test]
fn never_overwrite() {
    let root = tempfile::tempdir().unwrap();
    for f in [Format::Pdf, Format::Tex, Format::Word] {
        let file = root.path().join(format!("old.{}", f.ext()));
        fs::write(&file, "原内容").unwrap();
        assert!(write("新内容", None, &file, f, &Options::default()).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "原内容");
    }
}
#[test]
#[ignore = "requires Pandoc and Typst"]
fn paper_export() {
    let tmp = tempfile::Builder::new()
        .prefix("paper-check-")
        .tempdir_in("target")
        .unwrap()
        .keep()
        .canonicalize()
        .unwrap();
    eprintln!("{}", tmp.display());
    let source = tmp.join("原笔记.md");
    let md = format!(
        "# 动态场景研究\n\n见 \\ref{{fig:model}} 和 \\ref{{tab:score}}。\n\n<!-- fig:model -->\n![结构示意](sample.png)\n\n<!-- tab:score -->\n| 方法 | 指标 |\n|---|---|\n| A | 92 |\n\n$$x=\\frac{{1}}{{2}}$$\n\n{}",
        "这是中文段落，保留 **加粗** 与行内公式 $x^2$。\n\n".repeat(34)
    );
    fs::write(&source, &md).unwrap();
    image::open("assets/icons/Moyink.png")
        .unwrap()
        .thumbnail(96, 96)
        .save(tmp.join("sample.png"))
        .unwrap();
    let mut opts = Options {
        paper: 1,
        header: "研究笔记".into(),
        footer: "墨页".into(),
        ..Default::default()
    };
    for f in [Format::Pdf, Format::Word, Format::Tex] {
        for i in 0..if f == Format::Tex { 3 } else { 1 } {
            opts.template = i;
            let dest = tmp.join(format!("paper{i}.{}", f.ext()));
            write(&md, Some(&source), &dest, f, &opts).unwrap();
            let bytes = fs::read(&dest).unwrap();
            assert!(!bytes.is_empty());
            if f == Format::Tex {
                let tex = std::str::from_utf8(&bytes).unwrap();
                assert!(tex.contains(["{ctexart}", "{article}", "{ctexrep}"][i]));
                assert!(tex.contains("见 图 1 和 表 1。"));
                let media = tex
                    .split_once("{figures-")
                    .unwrap()
                    .1
                    .split_once('}')
                    .unwrap()
                    .0;
                assert!(tmp.join(format!("figures-{media}")).is_file());
            }
            assert!(write("replace", Some(&source), &dest, f, &opts).is_err());
            assert_eq!(fs::read(dest).unwrap(), bytes);
            assert_eq!(fs::read_to_string(&source).unwrap(), md);
        }
    }
    let rejected = tmp.join("missing.docx");
    assert!(
        write(
            "![missing](missing.png)",
            Some(&source),
            &rejected,
            Format::Word,
            &opts
        )
        .is_err()
    );
    assert!(!rejected.exists());
}
