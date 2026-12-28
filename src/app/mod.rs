pub(crate) mod diagnostics;
use crate::*;
pub(crate) mod termination;
pub(crate) mod updates;
mod window;
use window::open_editor;
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSString;

    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(bin) = exe.parent() else { return };
    let icon = if bin.ends_with("MacOS") {
        bin.join("../Resources/Moyink.icns")
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/Moyink.png")
    };
    let path = NSString::from_str(&icon.to_string_lossy());
    if let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &path) {
        let app = NSApplication::sharedApplication(main);
        // Supply a non-null image on AppKit's main thread, independent of Dock's cache.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

pub(crate) fn run() {
    #[cfg(target_os = "macos")]
    termination::install();
    let app = Application::new().with_assets(icons::Icons);
    #[cfg(target_os = "macos")]
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_editor(cx);
        }
    });
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        #[cfg(not(target_os = "macos"))]
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.on_action(|_: &Quit, cx| {
            if cx.windows().is_empty() {
                cx.quit()
            } else {
                termination::request()
            }
        });
        cx.bind_keys([
            KeyBinding::new("secondary-=", EnlargeText, None),
            KeyBinding::new("secondary-shift-=", EnlargeText, None),
            KeyBinding::new("secondary-+", EnlargeText, None),
            KeyBinding::new("secondary-shift-+", EnlargeText, None),
            KeyBinding::new("secondary--", ReduceText, None),
            KeyBinding::new("secondary-0", ResetText, None),
            KeyBinding::new("secondary-q", Quit, None),
            KeyBinding::new("secondary-j", Assistant, None),
            KeyBinding::new("secondary-l", AskSelection, None),
            KeyBinding::new("secondary-shift-i", RewriteSelection, None),
            KeyBinding::new("secondary-,", Preferences, None),
            KeyBinding::new("tab", CompleteMath, Some("MathChoices")),
            KeyBinding::new("ctrl-[", PreviousHint, Some("GhostSuggestion")),
            KeyBinding::new("ctrl-]", NextHint, Some("GhostSuggestion")),
            KeyBinding::new("tab", AcceptGhost, Some("GhostSuggestion")),
            KeyBinding::new("shift-tab", AcceptPiece, Some("GhostSuggestion")),
            KeyBinding::new("tab", NextField, Some("MoyinkField")),
            KeyBinding::new("shift-tab", PrevField, Some("MoyinkField")),
            KeyBinding::new("secondary-w", CloseNote, None),
            KeyBinding::new("secondary-shift-t", ReopenTab, None),
            KeyBinding::new("secondary-t", NewTab, None),
            KeyBinding::new("ctrl-tab", NextTab, None),
            KeyBinding::new("ctrl-shift-tab", PrevTab, None),
            KeyBinding::new("secondary-shift-r", Recent, None),
            KeyBinding::new("secondary-s", Save, None),
            KeyBinding::new("secondary-o", Open, None),
            KeyBinding::new("secondary-shift-o", Folder, None),
            KeyBinding::new("secondary-shift-b", Sidebar, None),
            KeyBinding::new("secondary-f", Find, None),
            KeyBinding::new("secondary-shift-f", FindFolder, None),
            KeyBinding::new("secondary-shift-p", Commands, None),
            KeyBinding::new("secondary-p", QuickOpen, None),
            KeyBinding::new("secondary-shift-k", NoteLinks, None),
            KeyBinding::new("secondary-shift-h", Versions, None),
            KeyBinding::new("secondary-alt-f", Replace, None),
            KeyBinding::new("secondary-g", FindNext, None),
            KeyBinding::new("secondary-shift-g", FindPrev, None),
            KeyBinding::new("secondary-shift-l", Outline, None),
            KeyBinding::new("secondary-e", Toggle, None),
            KeyBinding::new("escape", Finish, None),
        ]);
        cx.set_menus(vec![
            Menu {
                name: "墨页".into(),
                items: vec![
                    MenuItem::action("设置…", Preferences),
                    MenuItem::separator(),
                    MenuItem::action("退出墨页", Quit),
                ],
            },
            Menu {
                name: "文件".into(),
                items: vec![
                    MenuItem::action("打开…", Open),
                    MenuItem::action("左右分屏", SplitRight),
                    MenuItem::action("上下分屏", SplitBelow),
                    MenuItem::action("在独立窗口编辑", Detach),
                    MenuItem::action("新建标签", NewTab),
                    MenuItem::action("固定 / 取消固定标签", PinTab),
                    MenuItem::action("重新打开关闭的标签", ReopenTab),
                    MenuItem::action("关闭其他标签", CloseOthers),
                    MenuItem::action("最近打开", Recent),
                    MenuItem::action("打开目录…", Folder),
                    MenuItem::action("保存", Save),
                    MenuItem::action("导出 PDF…", ExportPdf),
                    MenuItem::action("导出 Word…", ExportWord),
                    MenuItem::action("导出 LaTeX…", ExportTex),
                    MenuItem::action("版本历史", Versions),
                    MenuItem::separator(),
                    MenuItem::action("上一标签", PrevTab),
                    MenuItem::action("下一标签", NextTab),
                    MenuItem::action("关闭标签", CloseNote),
                ],
            },
            Menu {
                name: "文献".into(),
                items: vec![
                    MenuItem::action("打开 PDF / 导入 BibTeX…", Open),
                    MenuItem::action("通过 DOI 导入…", ImportDoi),
                    MenuItem::action("从本机 Zotero 导入最近 100 条", Zotero),
                    MenuItem::action("插入引用…", Citations),
                    MenuItem::action("插入公式引用…", EquationRef),
                    MenuItem::action("插入图表引用…", CaptionRef),
                    MenuItem::action("生成或更新参考文献", Bibliography),
                    MenuItem::action("参考文献 · GB/T 7714", BibGB),
                    MenuItem::action("参考文献 · IEEE", BibIEEE),
                    MenuItem::action("参考文献 · APA", BibAPA),
                ],
            },
            Menu {
                name: "AI".into(),
                items: vec![
                    MenuItem::action("AI 助手", Assistant),
                    MenuItem::action("询问选区", AskSelection),
                    MenuItem::action("改写选区", RewriteSelection),
                ],
            },
            Menu {
                name: "视图".into(),
                items: vec![
                    MenuItem::action("沉浸写作", Immersive),
                    MenuItem::action("段落聚焦", ParagraphFocus),
                    MenuItem::action("打字机模式", Typewriter),
                    MenuItem::separator(),
                    MenuItem::action("放大正文", EnlargeText),
                    MenuItem::action("缩小正文", ReduceText),
                    MenuItem::action("恢复实际大小", ResetText),
                ],
            },
            Menu {
                name: "编辑".into(),
                items: vec![
                    MenuItem::action("命令面板…", Commands),
                    MenuItem::action("查找", Find),
                    MenuItem::action("目录搜索与替换", FindFolder),
                    MenuItem::action("快速打开", QuickOpen),
                    MenuItem::action("双向链接", NoteLinks),
                    MenuItem::action("知识关系图谱", Graph),
                    MenuItem::action("笔记标签", NoteTags),
                    MenuItem::action("从模板新建", NoteTemplates),
                    MenuItem::action("查找与替换", Replace),
                    MenuItem::action("下一处", FindNext),
                    MenuItem::action("上一处", FindPrev),
                    MenuItem::separator(),
                    MenuItem::action("加粗", Bold),
                    MenuItem::action("斜体", Italic),
                    MenuItem::action("链接", Link),
                    MenuItem::separator(),
                    MenuItem::action("文档大纲", Outline),
                    MenuItem::action("切换侧栏", Sidebar),
                ],
            },
        ]);
        open_editor(cx);
        #[cfg(target_os = "macos")]
        set_dock_icon();
    });
}
