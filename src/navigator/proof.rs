use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
pub(crate) struct Hit {
    pub offset: usize,
    pub kind: &'static str,
}
fn han(c: char) -> bool {
    matches!(c,'\u{3400}'..='\u{9fff}'|'\u{20000}'..='\u{2fa1f}')
}
pub(crate) fn inspect(doc: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut previous = 0;
    let mut skip = 0;
    for (event, range) in
        Parser::new_ext(doc, Options::ENABLE_MATH | Options::ENABLE_TABLES).into_offset_iter()
    {
        if hits.len() >= 256 {
            break;
        }
        match event {
            Event::Start(
                Tag::CodeBlock(_) | Tag::Image { .. } | Tag::Link { .. } | Tag::HtmlBlock,
            ) => skip += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::Link | TagEnd::HtmlBlock) => {
                skip -= 1
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let level = level as usize;
                if previous != 0 && level > previous + 1 {
                    hits.push(Hit {
                        kind: "标题跳级",
                        offset: range.start,
                    });
                }
                previous = level;
            }
            Event::Text(text) if skip == 0 && text.as_ref() == &doc[range.clone()] => {
                let mut word = None;
                let mut previous_word = "";
                let mut prev = ' ';
                let mut chars = text.char_indices().peekable();
                let mut recent = [' '; 8];
                let mut end = 0;
                while let Some((i, c)) = chars.next() {
                    let next = chars.peek().map_or(' ', |t| t.1);
                    if c.is_ascii_alphabetic() {
                        let start = *word.get_or_insert(i);
                        if !next.is_ascii_alphabetic() {
                            let current = &text[start..=i];
                            if current.eq_ignore_ascii_case(previous_word) {
                                hits.push(Hit {
                                    kind: "重复文字",
                                    offset: range.start + start,
                                });
                            }
                            word = None;
                            previous_word = current;
                        }
                    } else if !c.is_whitespace() {
                        previous_word = "";
                    }
                    let kind = if han(prev) && c.is_ascii_alphabetic()
                        || prev.is_ascii_alphabetic() && han(c)
                    {
                        Some("中英文间距")
                    } else if (han(prev) || han(next)) && ",;:!?".contains(c)
                        || c == '.' && han(prev) && (han(next) || next.is_whitespace())
                        || prev == c && "，。；：".contains(c)
                    {
                        Some("中文标点")
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        hits.push(Hit {
                            kind,
                            offset: range.start + i,
                        });
                    }
                    recent.rotate_left(1);
                    recent[7] = c;
                    if i >= end && han(c) {
                        for n in 1..=4 {
                            if recent[8 - 2 * n..8 - n] == recent[8 - n..]
                                && recent[8 - n..].iter().all(|c| han(*c))
                            {
                                let bytes =
                                    recent[8 - n..].iter().map(|c| c.len_utf8()).sum::<usize>();
                                end = i + c.len_utf8() + bytes;
                                hits.push(Hit {
                                    kind: "重复文字",
                                    offset: range.start + i + c.len_utf8() - bytes,
                                });
                                break;
                            }
                        }
                    }
                    prev = c;
                    if hits.len() >= 256 {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    hits
}

#[test]
fn flags_prose_without_touching_code_math_or_links() {
    assert_eq!(inspect("中文.").len(), 1);
    assert_eq!(inspect("note note")[0].kind, "重复文字");
    let doc = "# 标题\n\n### 测试\n\n使用Rust，使用使用，标点,错。\n\n`这是code` $这是math$ [网站](https://url/a中)\n\n~~~\n代码code\n~~~";
    let hits = inspect(doc);
    assert_eq!(
        hits.iter().map(|h| h.kind).collect::<Vec<_>>(),
        ["标题跳级", "中英文间距", "重复文字", "中文标点"]
    );
    assert_eq!(&doc[hits[1].offset..][..4], "Rust");
}
