use crate::*;
pub(crate) mod termination;
mod window;
use window::open_editor;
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
        bin.join("../Resources/Inkstone.icns")
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Inkstone.png")
    };
    let path = NSString::from_str(&icon.to_string_lossy());
    if let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &path) {
        let app = NSApplication::sharedApplication(main);
        // Supply a non-null image on AppKit's main thread, independent of Dock's cache.
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

pub(crate) fn run() {
    termination::install();
    let app = Application::new().with_assets(icons::Icons);
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_editor(cx);
        }
    });
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| {
            if cx.windows().is_empty() {
                cx.quit()
            } else {
                termination::request()
            }
        });
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-j", Assistant, None),
            KeyBinding::new("cmd-l", AskSelection, None),
            KeyBinding::new("cmd-shift-i", RewriteSelection, None),
            KeyBinding::new("cmd-,", Preferences, None),
            KeyBinding::new("tab", CompleteMath, Some("MathChoices")),
            KeyBinding::new("tab", AcceptGhost, Some("GhostSuggestion")),
            KeyBinding::new("shift-tab", AcceptPiece, Some("GhostSuggestion")),
            KeyBinding::new("tab", NextField, Some("InkstoneField")),
            KeyBinding::new("shift-tab", PrevField, Some("InkstoneField")),
            KeyBinding::new("cmd-w", CloseNote, None),
            KeyBinding::new("cmd-t", NewTab, None),
            KeyBinding::new("ctrl-tab", NextTab, None),
            KeyBinding::new("ctrl-shift-tab", PrevTab, None),
            KeyBinding::new("cmd-shift-r", Recent, None),
            KeyBinding::new("cmd-s", Save, None),
            KeyBinding::new("cmd-o", Open, None),
            KeyBinding::new("cmd-shift-o", Folder, None),
            KeyBinding::new("cmd-shift-b", Sidebar, None),
            KeyBinding::new("cmd-f", Find, None),
            KeyBinding::new("cmd-shift-f", FindFolder, None),
            KeyBinding::new("cmd-p", QuickOpen, None),
            KeyBinding::new("cmd-shift-k", NoteLinks, None),
            KeyBinding::new("cmd-shift-h", Versions, None),
            KeyBinding::new("cmd-alt-f", Replace, None),
            KeyBinding::new("cmd-g", FindNext, None),
            KeyBinding::new("cmd-shift-g", FindPrev, None),
            KeyBinding::new("cmd-shift-l", Outline, None),
            KeyBinding::new("cmd-e", Toggle, None),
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
                    MenuItem::action("最近打开", Recent),
                    MenuItem::action("打开目录…", Folder),
                    MenuItem::action("保存", Save),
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
                    MenuItem::action("生成或更新参考文献", Bibliography),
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
                name: "编辑".into(),
                items: vec![
                    MenuItem::action("查找", Find),
                    MenuItem::action("目录搜索与替换", FindFolder),
                    MenuItem::action("快速打开", QuickOpen),
                    MenuItem::action("双向链接", NoteLinks),
                    MenuItem::action("知识关系图谱", Graph),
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
        set_dock_icon();
    });
}
