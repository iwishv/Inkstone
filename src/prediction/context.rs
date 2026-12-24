use crate::Block;

fn head(text: &str, budget: usize) -> &str {
    &text[..text.floor_char_boundary(budget.min(text.len()))]
}
fn tail(text: &str, budget: usize) -> &str {
    &text[text.ceil_char_boundary(text.len().saturating_sub(budget))..]
}

pub(super) fn input(text: &str, at: usize, paper: Option<(&[Block], usize)>) -> String {
    let (left, right) = text.split_at(at);
    let after = head(right, 400.max(1200usize.saturating_sub(left.len())));
    let before = tail(left, 1200 - after.len());
    let mut data = serde_json::json!({"before":before,"after":after});
    if let Some((blocks, i)) = paper {
        let preceding = &blocks[..i];
        let title = preceding.iter().find(|b| b.heading == 1);
        let section = preceding.iter().rev().find(|b| b.heading > 1);
        let paragraph = |b: &&Block| {
            b.heading == 0 && !b.code && !b.formula && b.rows.is_empty() && b.fields.is_empty()
        };
        data["paper"] = serde_json::json!({
            "title":title.map(|b|head(&b.text,200)),
            "section":section.map(|b|head(&b.text,200)),
            "previous":preceding.last().filter(paragraph).map(|b|tail(&b.text,600)),
            "next":blocks.get(i+1).filter(paragraph).map(|b|head(&b.text,600)),
        });
    }
    data.to_string()
}

#[cfg(test)]
mod tests {
    use super::input;
    use crate::blocks;
    #[test]
    fn paper_is_opt_in_and_bounded() {
        let b = blocks("# 论文\n\n## 实验\n\n前文\n\n当前\n\n后文");
        let current = "字".repeat(900);
        let read = |paper| {
            serde_json::from_str::<serde_json::Value>(&input(&current, 1500, paper)).unwrap()
        };
        let data = read(None);
        assert!(data.get("paper").is_none());
        assert!(
            data["before"].as_str().unwrap().len() + data["after"].as_str().unwrap().len() <= 1200
        );
        let data = read(Some((&b, 3)));
        let p = &data["paper"];
        for (k, v) in [
            ("title", "论文"),
            ("section", "实验"),
            ("previous", "前文"),
            ("next", "后文"),
        ] {
            assert_eq!(p[k], v);
        }
    }
}
