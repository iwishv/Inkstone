use super::*;

type Command = (
    &'static str,
    &'static str,
    &'static str,
    fn() -> Box<dyn gpui::Action>,
);
const COMMANDS: &[Command] = &[
    ("沉浸写作", "immersive focus", "", || {
        Box::new(Immersive)
    }),
    ("段落聚焦", "paragraph focus", "", || {
        Box::new(ParagraphFocus)
    }),
    ("打字机模式", "typewriter", "", || Box::new(Typewriter)),
    ("放大正文", "zoom in", "+", || Box::new(EnlargeText)),
    ("缩小正文", "zoom out", "-", || Box::new(ReduceText)),
    ("恢复实际大小", "reset zoom", "0", || {
        Box::new(ResetText)
    }),
    ("快速打开", "quick open", "P", || Box::new(QuickOpen)),
    ("新建标签页", "new tab", "T", || Box::new(NewTab)),
    ("固定 / 取消固定标签", "pin unpin tab", "", || {
        Box::new(PinTab)
    }),
    (
        "重新打开关闭的标签",
        "reopen closed tab",
        "⇧T",
        || Box::new(ReopenTab),
    ),
    ("关闭其他标签", "close other tabs", "", || {
        Box::new(CloseOthers)
    }),
    ("打开文件", "open file", "O", || Box::new(Open)),
    ("打开目录", "open folder", "⇧O", || Box::new(Folder)),
    ("保存文件", "save file", "S", || Box::new(Save)),
    ("最近打开", "recent", "⇧R", || Box::new(Recent)),
    ("版本历史", "history versions", "⇧H", || {
        Box::new(Versions)
    }),
    ("查找", "find", "F", || Box::new(Find)),
    ("查找与替换", "replace", "⌥F", || Box::new(Replace)),
    ("目录搜索与替换", "search folder", "⇧F", || {
        Box::new(FindFolder)
    }),
    ("切换源码模式", "source markdown", "E", || {
        Box::new(Toggle)
    }),
    ("文档大纲", "outline", "⇧L", || Box::new(Outline)),
    ("切换侧栏", "sidebar", "⇧B", || Box::new(Sidebar)),
    ("左右分屏", "split right", "", || Box::new(SplitRight)),
    ("上下分屏", "split below", "", || Box::new(SplitBelow)),
    ("在独立窗口编辑", "detach window", "", || {
        Box::new(Detach)
    }),
    ("双向链接", "backlinks", "⇧K", || Box::new(NoteLinks)),
    ("知识关系图谱", "graph", "", || Box::new(Graph)),
    ("笔记标签", "tags", "", || Box::new(NoteTags)),
    ("从模板新建", "templates new", "", || {
        Box::new(NoteTemplates)
    }),
    ("插入文献引用", "cite", "", || Box::new(Citations)),
    ("插入公式引用", "eqref", "", || Box::new(EquationRef)),
    ("导出 PDF", "pdf", "", || Box::new(ExportPdf)),
    ("导出 Word", "docx", "", || Box::new(ExportWord)),
    ("导出 LaTeX", "tex", "", || Box::new(ExportTex)),
    ("插入图表引用", "figref", "", || Box::new(CaptionRef)),
    ("生成参考文献 · GB/T 7714", "gbt", "", || {
        Box::new(BibGB)
    }),
    ("生成参考文献 · IEEE", "ieee", "", || {
        Box::new(BibIEEE)
    }),
    ("生成参考文献 · APA", "apa", "", || Box::new(BibAPA)),
    ("通过 DOI 导入文献", "doi", "", || Box::new(ImportDoi)),
    ("加粗", "bold", "", || Box::new(Bold)),
    ("斜体", "italic", "", || Box::new(Italic)),
    ("插入链接", "link", "", || Box::new(Link)),
    ("AI 助手", "assistant", "J", || Box::new(Assistant)),
    ("询问选区", "ask selection", "L", || {
        Box::new(AskSelection)
    }),
    ("改写选区", "rewrite selection", "⇧I", || {
        Box::new(RewriteSelection)
    }),
    ("设置", "settings preferences", ",", || {
        Box::new(Preferences)
    }),
];

pub(super) fn items() -> Vec<Choice> {
    COMMANDS
        .iter()
        .map(|&(name, _, keys, _)| Choice {
            caption: name.into(),
            detail: if keys.is_empty() {
                String::new()
            } else if cfg!(target_os = "macos") {
                format!("⌘{keys}")
            } else {
                format!("Ctrl+{}", keys.replace('⇧', "Shift+").replace('⌥', "Alt+"))
            },
            insert: None,
            path: None,
        })
        .collect()
}

pub(super) fn rank(id: usize, q: &str) -> Option<usize> {
    let (name, keywords, _, _) = COMMANDS[id];
    score(name, q).into_iter().chain(score(keywords, q)).min()
}
pub(super) fn action(id: usize) -> Box<dyn gpui::Action> {
    (COMMANDS[id].3)()
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_commands() {
        let matches = |q: &str| {
            super::items()
                .into_iter()
                .enumerate()
                .filter(|(i, _)| super::rank(*i, q).is_some())
                .map(|(_, c)| c.caption)
                .collect::<Vec<_>>()
        };
        assert_eq!(matches("分屏"), matches("split"));
        assert_eq!(matches("分屏").len(), 2);
        assert_eq!(matches("quick open"), ["快速打开"]);
        assert!(matches("不存在的命令").is_empty());
    }
}
