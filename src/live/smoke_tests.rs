use super::*;

thread_local! {pub(super) static LAST:std::cell::RefCell<Option<Frame>>=Default::default();}

pub(crate) fn bottom_test(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        let tail =
            "我们提出 **HexPlane**，通过采样和融合计算时空点特征。 WIDE MODEL ".repeat(12) + "\n\n";
        s.doc = format!("{}{}文末标记", "第一段\n\n".repeat(300), tail.repeat(10));
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        assert_eq!(s.blocks.len(), 311);
        cx.notify();
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for step in 0..12 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(600))
                    .await;
                cx.update(|w, cx| {
                    let s = editor.read(cx);
                    let bounds = s.sheet.bounds();
                    let limit = s.sheet.max_offset().height;
                    let y = s.sheet.offset().y;
                    if matches!(step, 3 | 5 | 9 | 11) {
                        let last =
                            LAST.with(|f| f.borrow().as_ref().unwrap().layout.bounds().bottom());
                        eprintln!(
                            "step={step} window={:?} sheet={bounds:?} bottom={:?} max={limit:?} scroll={y:?} end={last:?}",
                            w.viewport_size(),
                            bounds.bottom()
                        );
                        assert!((limit + y).abs() < px(1.));
                        assert!((last - bounds.center().y).abs() < px(45.));
                        assert!(bounds.bottom() < w.viewport_size().height);
                        if step == 3 || step == 9 {
                            w.zoom_window();
                        } else if step == 5 {
                            s.sheet.set_offset(point(px(0.), y + px(180.)));
                            editor.update(cx, |_, cx| cx.notify());
                        }
                    } else if step == 7 {
                        assert!(limit + y > px(100.));
                        s.sheet.set_offset(point(px(0.), -limit));
                        editor.update(cx, |_, cx| cx.notify());
                    } else if step == 1 {
                        s.sheet
                            .set_offset(point(px(0.), -s.sheet.max_offset().height));
                        editor.update(cx, |_, cx| cx.notify());
                    }
                })
                .unwrap();
            }
            std::process::exit(0);
        })
        .detach();
}

#[cfg(feature = "layout-test")]
pub(crate) fn continuous_test(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = "甲😀乙\r\n\r\n末".into();
        s.newline = "\r\n";
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for (keys, expected) in [
                ("right enter", "甲\r\n\r\n😀乙\r\n\r\n末"),
                ("backspace", "甲😀乙\r\n\r\n末"),
                ("cmd-right shift-right shift-right x", "甲😀乙x"),
                ("cmd-z", "甲😀乙\r\n\r\n末"),
                ("cmd-shift-z", "甲😀乙x"),
                ("cmd-right enter", "甲😀乙x\r\n\r\n"),
                ("y", "甲😀乙x\r\n\r\ny"),
                ("cmd-left left z", "甲😀乙xz\r\n\r\ny"),
                ("cmd-z cmd-z", "甲😀乙x\r\n\r\n"),
                ("cmd-a x", "x"),
                ("cmd-z", "甲😀乙x\r\n\r\n"),
            ] {
                for k in keys.split_whitespace() {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(220))
                        .await;
                    cx.update(|w, cx| {
                        w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
                    })
                    .unwrap();
                }
                cx.update(|_, cx| {
                    let s = editor.read(cx);
                    eprintln!("{keys}: {:?}", s.snapshot(cx));
                    assert_eq!(s.snapshot(cx), expected);
                    assert_eq!(s.dirty, expected != s.saved);
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| s.restore_doc("abc\n\ndef".into(), 0, w, cx));
            })
            .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(350))
                .await;
            cx.update(|_, cx| {
                editor.update(cx, |s, cx| {
                    s.live.as_mut().unwrap().drag = true;
                    SECOND.with(|target| {
                        let f = target.borrow();
                        let f = f.as_ref().unwrap();
                        let p = f.point(3) + point(px(10.), px(10.));
                        s.drag_to(1, f, p, cx);
                    });
                });
                let range = editor.read(cx).selected_doc();
                eprintln!("drag: {range:?}");
                assert_eq!(range, Some(0..8));
            })
            .unwrap();
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    s.restore_doc("甲😀甲\n\n甲".into(), 0, w, cx);
                    s.live.as_mut().unwrap().select(0..3);
                });
            })
            .unwrap();
            for key in ["cmd-d", "cmd-d", "x", "y", "backspace", "cmd-z"] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(180))
                    .await;
                cx.update(|w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    let s = editor.read(cx);
                    eprintln!("multi {key}: {:?}", s.snapshot(cx));
                    match key {
                        "x" | "backspace" => assert_eq!(s.snapshot(cx), "x😀x\n\nx"),
                        "y" | "cmd-z" => assert_eq!(s.snapshot(cx), "xy😀xy\n\nxy"),
                        _ => {}
                    }
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    s.restore_doc("甲😀甲".into(), 0, w, cx);
                    s.live.as_mut().unwrap().select(0..3);
                    s.multi_key(&Keystroke::parse("cmd-d").unwrap(), w, cx);
                    s.replace_and_mark_text_in_range(None, "ren", None, w, cx);
                    s.replace_text_in_range(None, "人", w, cx);
                    assert_eq!(s.snapshot(cx), "人😀人");
                    let doc = "甲😀甲\n\n甲";
                    s.restore_doc(doc.into(), doc.len(), w, cx);
                    s.live.as_mut().unwrap().select(0..3);
                    for _ in 0..2 {
                        s.multi_key(&Keystroke::parse("cmd-d").unwrap(), w, cx);
                    }
                    assert_eq!(s.multi.ranges.len(), 3);
                    s.format_selection("**", w, cx);
                    assert_eq!(s.snapshot(cx), "**甲**😀**甲**\n\n**甲**");
                });
                w.dispatch_keystroke(Keystroke::parse("cmd-z").unwrap(), cx);
                assert_eq!(editor.read(cx).snapshot(cx), "甲😀甲\n\n甲");
                let doc = "e\u{301}😀\n\ne\u{301}";
                for (mark, expected) in [
                    ("$", "$e\u{301}$"),
                    ("[", "[e\u{301}](https://)"),
                    ("#d64b48", "<span style=\"color:#d64b48\">e\u{301}</span>"),
                    ("", "首\n尾"),
                ] {
                    editor.update(cx, |s, cx| {
                        s.restore_doc(doc.into(), doc.len(), w, cx);
                        s.live.as_mut().unwrap().select(0..3);
                        s.multi_key(&Keystroke::parse("cmd-d").unwrap(), w, cx);
                        assert!(s.multi.ranges[0].start > s.multi.ranges[1].start);
                        if mark.is_empty() {
                            assert!(s.multi_input(expected, None, w, cx));
                        } else {
                            s.format_selection(mark, w, cx);
                        }
                        assert_eq!(s.snapshot(cx), format!("{expected}😀\n\n{expected}"));
                    });
                    w.dispatch_keystroke(Keystroke::parse("cmd-z").unwrap(), cx);
                    assert_eq!(editor.read(cx).snapshot(cx), doc);
                }
                eprintln!("Wrapped selections, combining marks, multiline edits and undo passed");
            })
            .unwrap();
            std::process::exit(0);
        })
        .detach();
}
#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, window: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc = "**墨页** 与 *排版*".to_string();
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(0, false, window, cx);
    });
    window
        .to_async(cx)
        .spawn(async move |cx| {
            for (key, expected) in [
                ("right", "**墨页** 与 排版"),
                ("cmd-right", "墨页 与 排版"),
                ("x", "墨页 与 排版x"),
                ("backspace", "墨页 与 排版"),
                ("cmd-z", "墨页 与 排版x"),
                ("cmd-shift-z", "墨页 与 排版"),
            ] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                cx.update(|w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                cx.update(|_, cx| {
                    let s = editor.read(cx);
                    let frame = s.live.as_ref().unwrap().frame.as_ref().unwrap();
                    eprintln!("{key}: {}", frame.view.text);
                    assert_eq!(frame.view.text, expected);
                    assert_eq!(s.snapshot(cx) == s.saved, !expected.ends_with('x'));
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                for text in ["**加粗**后", "$$x$$后", "***", "* 列表"] {
                    editor.update(cx, |s, cx| {
                        s.restore_doc(String::new(), 0, w, cx);
                        for ch in text.chars() {
                            s.replace_text_in_range(None, &ch.to_string(), w, cx);
                        }
                        assert_eq!(s.snapshot(cx), text);
                        assert_eq!(s.live.as_ref().unwrap().cursor(), text.len());
                        s.travel_edits(false, 1, w, cx);
                        assert_ne!(s.snapshot(cx), text);
                        s.travel_edits(true, 1, w, cx);
                        assert_eq!(s.snapshot(cx), text);
                        eprintln!("Input and undo/redo passed: {text}");
                    });
                }
            })
            .unwrap();
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    s.restore_doc(String::new(), 0, w, cx);
                    for input in ["`", "`", "`", "rust"] {
                        s.replace_text_in_range(None, input, w, cx);
                    }
                    assert_eq!(s.snapshot(cx), "```rust");
                });
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                editor.update(cx, |s, cx| {
                    assert_eq!(s.snapshot(cx), "```rust\n\n```");
                    assert_eq!(s.live.as_ref().unwrap().cursor(), 8);
                    s.travel_edits(false, 1, w, cx);
                    assert_eq!(s.snapshot(cx), "```rust");
                    s.travel_edits(true, 1, w, cx);
                    assert_eq!(s.snapshot(cx), "```rust\n\n```");
                    let doc = "```rust\nfn main() {}\n```";
                    s.restore_doc(doc.into(), doc.find('}').unwrap(), w, cx);
                });
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                editor.update(cx, |s, cx| {
                    assert_eq!(s.snapshot(cx), "```rust\nfn main() {\n    \n}\n```");
                    s.replace_text_in_range(None, "*", w, cx);
                    assert_eq!(s.snapshot(cx), "```rust\nfn main() {\n    *\n}\n```");
                });
            })
            .unwrap();
            cx.background_executor()
                .timer(std::time::Duration::from_millis(450))
                .await;
            cx.update(|_, cx| {
                let s = editor.read(cx);
                assert_eq!(
                    s.live.as_ref().unwrap().frame.as_ref().unwrap().view.text,
                    s.snapshot(cx)
                );
                eprintln!("Code editing, indentation and literal star passed");
            })
            .unwrap();
            std::process::exit(0);
        })
        .detach();
}
#[cfg(feature = "layout-test")]
pub(crate) fn block_test(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    editor.update(cx, |s, cx| {
        s.doc =
            "| A | B |\n|---|---|\n| x | y |\n\n- 项目\n\n![图](assets/icons/Moyink.png)\n\n$$x$$"
                .into();
        s.path = Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sample.md"));
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit_part(0, Some(2), false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for step in 0..7 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(650))
                    .await;
                cx.update(|w, cx| {
                    let press = |key: &str, w: &mut Window, cx: &mut App| {
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    };
                    match step {
                        0 => {
                            press("a", w, cx);
                            press("tab", w, cx);
                        }
                        1 => {
                            press("b", w, cx);
                            press("enter", w, cx);
                            editor.update(cx, |s, cx| {
                                assert_eq!(s.blocks[0].rows.len(), 3);
                                assert!(
                                    s.snapshot(cx).contains("| ax | by |"),
                                    "{:?}",
                                    s.snapshot(cx)
                                );
                                s.edit(1, false, w, cx);
                            });
                        }
                        2 => {
                            press("cmd-right", w, cx);
                            press("enter", w, cx);
                        }
                        3 => {
                            press("c", w, cx);
                            editor.update(cx, |s, cx| {
                                assert!(s.snapshot(cx).contains("- 项目\n- c"));
                                s.edit(2, false, w, cx);
                            });
                        }
                        4 => editor.update(cx, |s, cx| {
                            s.replace_text_in_range(Some(2..3), "图标", w, cx);
                            assert_eq!(
                                s.live.as_ref().unwrap().preview[0].images,
                                ["assets/icons/Moyink.png"]
                            );
                        }),
                        5 => editor.update(cx, |s, cx| {
                            s.edit(3, false, w, cx);
                            s.replace_text_in_range(Some(2..3), "y^2", w, cx);
                        }),
                        _ => {
                            let s = editor.read(cx);
                            assert_eq!(s.live.as_ref().unwrap().preview[0].maths[0].1, "y^2");
                            assert!(
                                s.snapshot(cx)
                                    .ends_with("![图标](assets/icons/Moyink.png)\n\n$$y^2$$")
                            );
                        }
                    }
                    eprintln!("block test step {step} passed");
                })
                .unwrap();
            }
            for _ in 0..40 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                if cx
                    .update(|_, cx| {
                        editor
                            .read(cx)
                            .math_cache
                            .get(&("y^2".to_string(), true))
                            .is_some_and(Option::is_some)
                    })
                    .unwrap()
                {
                    eprintln!("updated LaTeX rendered");
                    std::process::exit(0);
                }
            }
            std::process::exit(1);
        })
        .detach();
}
