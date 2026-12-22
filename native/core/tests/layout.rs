use inkstone_core::blocks;

#[test]
fn quoted_table() {
    let doc = "> **表 1**\n>\n> | A | B |\n> |---|---|\n> | 1 | 2 |\n";
    let b=blocks(doc);
    let t=b.iter().find(|b| !b.rows.is_empty()).expect("missing table");
    assert_eq!(&doc[t.source.clone()], "> | A | B |\n> |---|---|\n> | 1 | 2 |");
    assert!(b.windows(2).all(|w| w[0].source.end <= w[1].source.start));
    assert_eq!(t.rows.len(),2);
    assert_eq!(&t.text[t.rows[1][1].clone()],"2");
    assert!(b.iter().any(|b| b.rows.is_empty() && b.text.contains("表 1")), "missing caption");
}

#[test]
fn local_picture(){
    let b=blocks("![](fig.png)");
    assert_eq!(b[0].images, ["fig.png"]);
}

#[test]
fn nested_sum_limits_and_scripts(){
    let source=r"$$\mathbf{V}=\sum_{r=1}^{R_1}\mathbf{M}_r^{XY}\circ\mathbf{v}_r^{Z}\circ\mathbf{v}_r^{1}\cdot f^{1}(t)_r+\sum_{i=1}^{R_t}\hat{\mathbf{V}}_i\quad\text{(3)}$$";
    let b=blocks(source);
    let atoms=b[0].equation.as_ref().unwrap();
    let sums:Vec<_>=atoms.iter().filter(|a|a.symbol=="∑").collect();
    assert_eq!(sums.len(),2);
    assert_eq!(sums[0].upper[0].lower[0].symbol,"1");
    assert_eq!(sums[0].lower[0].symbol,"r");
    let m=&atoms[3];
    assert!(m.bold);
    assert_eq!(m.upper.len(),2);
    assert_eq!(m.lower[0].symbol,"r");
    assert!(atoms.iter().any(|a|a.hat&&a.body[0].bold&&a.lower[0].symbol=="i"));
    assert_eq!(atoms.last().unwrap().symbol,"(3)");
    assert_eq!(blocks(r"$$\sum \unsupported{A}$$")[0].text,r"\sum \unsupported{A}");
}

#[test]
fn hexplane_equations(){
    for source in [
        r"$$\mathbf{V}_t = \sum_{i=1}^{R_t} f(t)_i \cdot \hat{\mathbf{V}}_i \quad \text{(2)}$$",
        r"$$\mathbf{M}_r^{XY} \circ \mathbf{v}_r^{Z}$$",
        r"$$\mathbf{V}$$",
    ] {
        let b=blocks(source);
        assert!(b[0].formula);
        assert!(!b[0].text.contains('\\'),"{}",b[0].text);
        assert_eq!(&source[b[0].source.clone()],source);
    }
}

#[test]
fn author_block() {
    let source="<p align=\"center\">\r\n甲 &emsp; 乙<br>\r\n大学<br />\r\n邮件<br>\r\n年份\r\n</p>";
    let b=blocks(source);
    assert_eq!(b[0].text,"甲 \u{2003} 乙\n大学\n邮件\n年份");
    assert_eq!(&source[b[0].source.clone()],source);
    assert!(b[0].centered);
}

#[test]
fn html_breaks_respect_code() {
    let b=blocks("一<br>\n二<br/>三\n\n~~~html\n<p align=\"center\">&emsp;<br></p>\n~~~");
    assert_eq!(b[0].text,"一\n二\n三");
    assert_eq!(b[1].text,"<p align=\"center\">&emsp;<br></p>");
    assert!(!b[1].centered);
}

#[test]
fn tables_are_not_raw_paragraphs() {
    let demo = "## 表格\r\n\r\n| 字段 | 含义 |\r\n| --- | --- |\r\n| 测试 | **中文** |\r\n";
    let doc = std::env::var("INKSTONE_SAMPLE").ok()
        .map(|p| std::fs::read_to_string(p).unwrap()).unwrap_or_else(||demo.to_owned());
    let b=blocks(&doc);
    let tables:Vec<_>=b.iter().filter(|b|!b.code && doc[b.source.clone()].trim_start_matches(['>', ' ']).starts_with('|')).collect();
    let raw=tables.iter().filter(|b|b.text.contains("---")).count();
    println!("tables={} raw={} code={} headings={}",tables.len(),raw,b.iter().filter(|b|b.code).count(),b.iter().filter(|b|b.heading!=0).count());
    assert!(!tables.is_empty());
    assert_eq!(raw,0);
    for b in tables {
        assert!(b.rows.len()>=2);
        assert!(b.rows.iter().all(|r|r.len()==b.align.len()));
        assert!(b.rows.iter().flatten().all(|r|b.text.get(r.clone()).is_some()));
        println!("rows={} columns={}",b.rows.len(),b.align.len());
    }
}
