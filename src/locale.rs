use std::cell::Cell;
thread_local! {static ENGLISH: Cell<bool> = const {Cell::new(false)};}
#[derive(Default, Copy, Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Language {
    #[default]
    System,
    Chinese,
    English,
}
impl Language {
    fn english(self, system: &str) -> bool {
        match self {
            Self::System => system
                .split(['-', '_', '.'])
                .next()
                .is_some_and(|l| l.eq_ignore_ascii_case("en")),
            Self::English => true,
            Self::Chinese => false,
        }
    }
    pub fn activate(self, cx: &mut gpui::App) {
        let en = self.english(&sys_locale::get_locale().unwrap_or_default());
        if ENGLISH.replace(en) != en {
            crate::app::menus(cx);
            cx.refresh_windows();
        }
    }
}
pub(crate) fn tr(s: &'static str) -> &'static str {
    if !ENGLISH.get() {
        return s;
    }
    english_label(s)
}
pub(crate) fn is_english() -> bool {
    ENGLISH.get()
}
pub(crate) fn display(s: &str) -> &str {
    if ENGLISH.get() { english_label(s) } else { s }
}
pub(crate) fn english_label(s: &str) -> &str {
    match s {
        "设置…" => "Settings…",
        "退出墨页" => "Quit Moyink",
        "文件" => "File",
        "打开…" => "Open…",
        "左右分屏" => "Split Right",
        "上下分屏" => "Split Below",
        "在独立窗口编辑" => "Move to New Window",
        "新建标签" => "New Tab",
        "固定 / 取消固定标签" => "Pin / Unpin Tab",
        "重新打开关闭的标签" => "Reopen Closed Tab",
        "关闭其他标签" => "Close Other Tabs",
        "最近打开" => "Recent",
        "打开目录…" => "Open Folder…",
        "保存" => "Save",
        "导出 PDF…" => "Export PDF…",
        "导出 Word…" => "Export Word…",
        "导出 LaTeX…" => "Export LaTeX…",
        "撤销与重做" => "Undo & Redo",
        "排版检查" => "Typography Check",
        "正在检查排版…" => "Checking typography…",
        "仅提示 · 选择后跳转至所在段落 · 最多 256 项" => {
            "Suggestions only · Select to jump to the paragraph · Up to 256"
        }
        "未发现排版问题" => "No typography issues found",
        "标题跳级" => "Skipped heading level",
        "中英文间距" => "Chinese–English spacing",
        "重复文字" => "Possible repetition",
        "中文标点" => "Chinese punctuation",
        "与下一张图并排" => "Pair with next image",
        "拆分并排图片" => "Separate images",
        "与右侧合并" => "Merge right",
        "拆分单元格" => "Split cell",
        "图片管理" => "Image Manager",
        "压缩副本" => "Compress Copy",
        "版本历史" => "Version History",
        "上一标签" => "Previous Tab",
        "下一标签" => "Next Tab",
        "关闭标签" => "Close Tab",
        "文献" => "References",
        "打开 PDF / 导入 BibTeX…" => "Open PDF / Import BibTeX…",
        "通过 DOI 导入…" => "Import via DOI…",
        "从本机 Zotero 导入最近 100 条" => "Import Last 100 Zotero Entries",
        "插入引用…" => "Insert Citation…",
        "插入公式引用…" => "Insert Equation Reference…",
        "插入图表引用…" => "Insert Figure or Table Reference…",
        "生成或更新参考文献" => "Update Bibliography",
        "参考文献 · GB/T 7714" => "Bibliography · GB/T 7714",
        "参考文献 · IEEE" => "Bibliography · IEEE",
        "参考文献 · APA" => "Bibliography · APA",
        "AI 助手" => "AI Assistant",
        "询问选区" => "Ask about Selection",
        "改写选区" => "Rewrite Selection",
        "视图" => "View",
        "沉浸写作" => "Distraction-Free Writing",
        "段落聚焦" => "Paragraph Focus",
        "打字机模式" => "Typewriter Mode",
        "放大正文" => "Zoom In",
        "缩小正文" => "Zoom Out",
        "恢复实际大小" => "Reset Zoom",
        "编辑" => "Edit",
        "命令面板…" => "Command Palette…",
        "查找" => "Find",
        "目录搜索与替换" => "Find and Replace in Folder",
        "快速打开" => "Quick Open",
        "双向链接" => "Backlinks",
        "知识关系图谱" => "Knowledge Graph",
        "笔记标签" => "Tags",
        "从模板新建" => "New from Template",
        "查找与替换" => "Find and Replace",
        "下一处" => "Find Next",
        "上一处" => "Find Previous",
        "加粗" => "Bold",
        "斜体" => "Italic",
        "链接" => "Link",
        "文档大纲" => "Outline",
        "切换侧栏" => "Toggle Sidebar",
        "设置" => "Settings",
        "目录" => "Folder",
        "大纲" => "Outline",
        "最近" => "Recent",
        "打开" => "Open",
        "源码" => "Source",
        "预览" => "Preview",
        "刷新" => "Refresh",
        "取消" => "Cancel",
        "确认" => "Confirm",
        "重命名" => "Rename",
        "移到废纸篓" => "Trash",
        "打开目录" => "Open Folder",
        "清空记录" => "Clear History",
        "工作区" => "Workspaces",
        "最近笔记" => "Recent Notes",
        "对比" => "Compare",
        "跟随系统" => "System",
        "浅色" => "Light",
        "深色" => "Dark",
        "外观与背景" => "Appearance",
        "字体与排版" => "Typography",
        "写作体验" => "Writing",
        "出版与导出" => "Publishing",
        "快捷键" => "Shortcuts",
        "AI 与模型" => "AI & Models",
        "自定义工具栏" => "Toolbar",
        "更新与维护" => "Maintenance",
        "偏好设置" => "Preferences",
        "扩展与同步" => "Extensions & Sync",
        "系统" => "System",
        "自定义主题" => "Custom Theme",
        "外观" => "Appearance",
        "写作背景" => "Writing Background",
        "自定义背景与文字" => "Custom colors",
        "编辑配色  ›" => "Colors  ›",
        "字体" => "Fonts",
        "纯白" => "White",
        "暖纸" => "Warm",
        "护眼绿" => "Green",
        "经典" => "Classic",
        "夜间" => "Night",
        "应用并保存" => "Apply & Save",
        "恢复本模式默认配色" => "Reset Colors",
        "导入主题" => "Import Theme",
        "导出主题" => "Export Theme",
        "纸张与面板" => "Paper & Panels",
        "正文" => "Body",
        "强调色" => "Accent",
        "命令面板" => "Command Palette",
        "新建标签页" => "New Tab",
        "打开文件" => "Open File",
        "保存文件" => "Save File",
        "切换源码模式" => "Toggle Source",
        "一级标题" => "Heading 1",
        "二级标题" => "Heading 2",
        "三级标题" => "Heading 3",
        "四级标题" => "Heading 4",
        "五级标题" => "Heading 5",
        "六级标题" => "Heading 6",
        "删除线" => "Strikethrough",
        "行内代码" => "Inline Code",
        "行内公式" => "Inline Math",
        "引用" => "Blockquote",
        "无序列表" => "Bulleted List",
        "有序列表" => "Numbered List",
        "任务列表" => "Task List",
        "工具" => "Tools",
        "发送" => "Send",
        "新对话" => "New Chat",
        "配置" => "Configure",
        "历史" => "History",
        "聚焦" => "Focus",
        "打字机" => "Typewriter",
        "沉浸" => "Focus Mode",
        "关闭" => "Close",
        "保存并使用" => "Save & Use",
        "返回" => "Back",
        "导出 PDF" => "Export PDF",
        "导出 Word" => "Export Word",
        "导出 LaTeX" => "Export LaTeX",
        "插入链接" => "Insert Link",
        "插入文献引用" => "Insert Citation",
        "插入公式引用" => "Insert Equation Reference",
        "插入图表引用" => "Insert Figure or Table Reference",
        "通过 DOI 导入文献" => "Import via DOI",
        "生成参考文献 · APA" => "Bibliography · APA",
        "生成参考文献 · IEEE" => "Bibliography · IEEE",
        "生成参考文献 · GB/T 7714" => "Bibliography · GB/T 7714",
        "设置 · 墨页" => "Settings · Moyink",
        "插件管理" => "Plugins",
        "Git 版本管理" => "Git",
        "WebDAV 同步" => "WebDAV",
        "性能监控" => "Performance",
        "‹ 版本列表" => "‹ Versions",
        "‹ 返回" => "‹ Back",
        "停止生成" => "Stop",
        "全部替换" => "Replace All",
        "切换方向" => "Switch Layout",
        "剪贴板图片转 LaTeX" => "Image to LaTeX",
        "取消授权" => "Revoke",
        "复制代码" => "Copy Code",
        "完成" => "Done",
        "应用到选区" => "Apply to Selection",
        "恢复工具栏默认布局" => "Reset Toolbar",
        "恢复默认值" => "Reset",
        "恢复默认快捷键" => "Reset Shortcuts",
        "打开 AI 设置" => "AI Settings",
        "插件目录" => "Plugins Folder",
        "搜索" => "Search",
        "撤销上次批量替换" => "Undo Batch",
        "替换当前" => "Replace",
        "清理缓存" => "Clear Cache",
        "用 ChatGPT 登录" => "Sign in with ChatGPT",
        "确定" => "OK",
        "确认导入" => "Import Colors",
        "确认恢复此版" => "Restore Version",
        "确认批量替换" => "Replace All",
        "移除" => "Remove",
        "移除已保存密钥" => "Remove Key",
        "语言" => "Language",
        "退出墨页中的 ChatGPT" => "Sign Out",
        "退出沉浸" => "Exit Focus",
        "配置模型与账号" => "Models & Accounts",
        "重新加载" => "Reload",
        "＋ 文件夹" => "+ Folder",
        "＋ 笔记" => "+ Note",
        "PDF 纸张" => "PDF Paper",
        "PDF 页边距（毫米）" => "PDF Margins (mm)",
        "TeX 模板" => "TeX Template",
        "从此分支" => "Branch",
        "使用 # 标题生成大纲" => "Add headings to build an outline",
        "内容相同" => "Identical",
        "即时生效" => "Applied immediately",
        "启动时检查更新" => "Check for updates at startup",
        "图片不透明度" => "Opacity",
        "图片与公式缓存" => "Images & formulas",
        "墨页 · 文字预览" => "Moyink · Sample text",
        "复制" => "Copy",
        "暂无可显示的笔记" => "No notes",
        "暂无最近打开的文件" => "No recent notes",
        "更改即时生效" => "Changes apply immediately",
        "未找到匹配的字体" => "No matching fonts",
        "本地诊断日志 · 最多 10 份" => "Diagnostics · Last 10 logs",
        "模型 ID" => "Model ID",
        "正在刷新…" => "Refreshing…",
        "正在加载背景图片…" => "Loading image…",
        "沉浸模式" => "Distraction-Free Writing",
        "没有匹配的设置" => "No settings found",
        "点击右侧按键后录入新组合，Esc 取消。" => {
            "Click a shortcut to change it. Esc to cancel."
        }
        "纯文本" => "Plain Text",
        "编辑重试" => "Edit & Retry",
        "背景图片" => "Background Image",
        "连接方式" => "Connection",
        "选中文字显示工具栏" => "Selection toolbar",
        "链接与强调" => "Links & Accent",
        "搜索本机字体" => "Search Fonts",
        "搜索目录内的笔记" => "Search Folder",
        "搜索设置…" => "Search Settings…",
        "替换为" => "Replace with",
        "查找 Markdown" => "Find Markdown",
        "应用更新" => "App Updates",
        "当前文档" => "Current Document",
        "排版" => "Typography",
        "标题栏右侧 · 目录和设置固定保留" => {
            "Title bar · Folder and Settings are fixed"
        }
        "维护" => "Maintenance",
        "编辑器排版" => "Editor Layout",
        "进程驻留内存" => "Resident Memory",
        "已开启" => "On",
        "已关闭" => "Off",
        "中文字体" => "Chinese Font",
        "英文字体" => "Latin Font",
        "代码字体" => "Code Font",
        "正文字号" => "Font Size",
        "行距" => "Line Height",
        "段间距" => "Paragraph Spacing",
        "正文宽度" => "Text Width",
        "目录搜索" => "Folder Search",
        "− 当前" => "− Current",
        "+ 变更后" => "+ New",
        "编辑深色模式 · HEX 色值" => "Dark · HEX Colors",
        "编辑浅色模式 · HEX 色值" => "Light · HEX Colors",
        "语义" => "Semantic",
        "批量替换" => "Batch",
        "最近操作" => "Recent",
        "启用" => "Enable",
        "禁用" => "Disable",
        "恢复" => "Restore",
        "链接笔记" => "Link Note",
        "插入内容" => "Insert",
        "代码块语言" => "Code Language",
        "AI 行内改写" => "Inline AI",
        "就绪" => "Ready",
        "没有更改" => "No changes",
        "尚未保存" => "Unsaved",
        "已打开目录" => "Folder opened",
        "默认" => "Default",
        "未命名" => "Untitled",
        "选择图片" => "Choose Image",
        "多步骤任务" => "Plan",
        "智能引用" => "Sources",
        "项目规则" => "Rules",
        "保存当前字体、间距与配色为自定义" => "Save Custom Style",
        "原标签已关闭或有冲突，停止同步。请复制内容后重开。" => {
            "The original tab is closed or conflicted. Copy your text and reopen."
        }
        "墨页" => "Moyink",
        "在图上拖动框选 · 保存为新图片，保留原图" => {
            "Drag to crop · Save as a copy and keep the original"
        }
        "发布页 ↗" => "Releases ↗",
        "重试" => "Retry",
        "本篇插图缓存已满" => "Image cache full for this note",
        "正在加载图像…" => "Loading image…",
        "关闭  Esc ×" => "Close  Esc ×",
        "仅支持本地图片和 ar5iv 论文插图" => {
            "Only local images and ar5iv figures are supported"
        }
        "工作区快照" => "Workspace Snapshot",
        "每个目录保留一份布局，不保存正文。恢复时保留其他标签。" => {
            "One layout per folder. No note text is stored. Other tabs stay open."
        }
        "保存快照" => "Save Snapshot",
        "恢复快照" => "Restore Snapshot",
        "自动下载稳定版" => "Download stable updates automatically",
        "语言 / Language" => "Language / 语言",
        "手动同步单篇笔记 · 账号密码仅本次使用" => {
            "Sync one note manually · Credentials last for this session only"
        }
        "比较本地与远端" => "Compare Local and Remote",
        "服务器未返回强 ETag，不允许覆盖远端" => {
            "No strong ETag. Remote overwrite blocked."
        }
        "标题、模型、对话内容或新名称" => "Title, model, conversation or new name",
        "搜索笔记，或输入 MCP 服务名 [工具名 JSON参数]" => {
            "Search notes or enter an MCP server [tool JSON]"
        }
        "搜索笔记" => "Search Notes",
        "回复写入文件" => "Save Reply to File",
        "智能补全 · 点击选择模型或再次点击关闭" => {
            "Completion · Select a model or click again to disable"
        }
        "Ctrl+[ / Ctrl+] 切换 · ↵ 代表另起一段。每次最多 3 个候选，可能增加输出费用。" => {
            "Ctrl+[ / Ctrl+] to cycle · ↵ starts a paragraph. Up to 3 candidates may increase cost."
        }
        "开启后另附本文标题、章节和相邻段落片段，最多 1600 字节。" => {
            "Includes title, section and nearby excerpts (up to 1,600 bytes)."
        }
        "搜索会话" => "Search Chats",
        "清空搜索" => "Clear Search",
        "返回对话" => "Back to Chat",
        "上方输入框填写新名称后点重命名" => {
            "Enter a new name above and click Rename"
        }
        "删除会话" => "Delete Chat",
        "MCP 正在执行…" => "Running MCP…",
        "仅确认可信程序。外部工具可能联网、修改文件，不能由墨页撤销。" => {
            "Only approve trusted tools. They can access the network and edit files beyond Moyink’s undo history."
        }
        "确认执行以上请求" => "Approve Request",
        "取消调用" => "Cancel Call",
        "预览 MCP 请求" => "Preview MCP Request",
        "附到对话 · 不附目录" => "Attach to chat only",
        "丢弃结果" => "Discard Result",
        "目录状态" => "Folder Status",
        "提交历史" => "Commit History",
        "当前笔记 · 只操作保存到磁盘的版本" => "Current note · Saved version only",
        "差异" => "Diff",
        "暂存" => "Stage",
        "取消暂存" => "Unstage",
        "仅提交当前笔记到本地" => "Commit This Note Locally",
        "输入需求，或拖入文本文件和图片…" => {
            "Enter a request or drop text files and images…"
        }
        "模型 ID，多个用逗号分隔" => "Model IDs, comma-separated",
        "留空保留原地址的密钥" => "Leave blank to keep the key for the existing endpoint",
        "输入问题或修改要求…" => "Ask a question or describe an edit…",
        "自定义 Skill" => "Custom Skills",
        "添加 .md 后点击自定义 Skill 刷新。{{input}} 代表当前输入。点击名称填入，确认后再发送。" => {
            "Add .md files, then click Custom Skills to refresh. {{input}} is your draft. Click a name to insert, then review and send."
        }
        "替换" => "Replace",
        "先在正文选中文字，再执行命令。仅支持本地 JSON 模板，不执行脚本。" => {
            "Select text first. Local JSON templates only; no scripts run."
        }
        "移动选中块 · ⌥ / Alt 拖动复制" => "Move blocks · Hold Alt or Option to copy",
        "测量中" => "Measuring…",
        "采样中…" => "Sampling…",
        "等待渲染" => "Waiting for render",
        "本次监测峰值" => "Session peak",
        "平均" => "Average",
        "正在恢复工作区…" => "Restoring workspace…",
        "启动至首个窗口帧" => "Time to first frame",
        "每 2 秒采样，最多显示最近 60 秒。离开即停止。" => {
            "Samples every 2 seconds for up to 60 seconds. Stops when closed."
        }
        "编辑器 · 最近 120 帧" => "Editor · Last 120 frames",
        "从构建界面到正文预绘制，不含 GPU 显示时间。" => {
            "From layout to prepaint, excluding GPU presentation."
        }
        "本窗口最近 20 次 Agent 请求 · 不存正文" => {
            "Last 20 Agent requests in this window · No document text"
        }
        "暂无任务记录" => "No tasks yet",
        "墨页 · 在这里写下你的想法。" => "Moyink · Write your ideas here.",
        "PNG、JPEG、WebP · 仅保存本机路径，不随笔记导出" => {
            "PNG, JPEG, WebP · Local path only. Not included in exports."
        }
        "停止" => "Stop",
        "保留原行" => "Keep Original Line",
        "采用此行" => "Accept Line",
        "采用剩余建议" => "Accept Remaining",
        "取消改写" => "Cancel Rewrite",
        "回车采用此行 · Esc 取消" => "Enter accepts this line · Esc cancels",
        "继续调整" => "Refine",
        "清空问答" => "Clear Conversation",
        "输入名称或关键词…" => "Name or keyword…",
        "选中文字后输入批注…" => "Select text and enter a comment…",
        "选区翻译" => "Translate Selection",
        "收起译文" => "Hide Translation",
        "暂无批注" => "No annotations",
        "替换为（留空删除匹配内容）" => "Replace with (blank to delete)",
        "路径筛选（可选）  例如：论文/ .md -草稿" => {
            "Path filter (optional) e.g. papers/ .md -draft"
        }
        "使用 Nexus 时，请求和附带的文档内容会经该平台转发。" => {
            "Nexus forwards your requests and attached content."
        }
        "仅使用可信地址。本机 Ollama 可留空。更换地址后需要重新填写密钥。" => {
            "Use trusted endpoints only. Local Ollama may not need a key. Re-enter your key when changing endpoints."
        }
        "登录官方平台获取 Key" => "Get an API Key",
        "按 DeepSeek 开放平台 API 账户余额计费" => "Billed to your DeepSeek API balance",
        "全部标签" => "All Tags",
        "添加到本篇" => "Add to Note",
        "本篇改名" => "Rename in Note",
        "从本篇移除" => "Remove from Note",
        "有可用更新" => "Update Available",
        "本次检索原文 · 点击核对发送时的片段" => {
            "Retrieved excerpts · Check what was sent"
        }
        "切换服务商后，继续对话会附带最近 6 轮记录" => {
            "Continuing with a different provider sends the last 6 exchanges"
        }
        "引用：@笔记.md、@{选区}、@{#标题}、@{资料/}" => {
            "References: @note.md, @{选区}, @{#heading}, @{folder/}"
        }
        "通过 Nexus 接入多种 AI 模型" => "Access multiple AI models via Nexus",
        "配置 Nexus" => "Set Up Nexus",
        "取消任务" => "Cancel Task",
        "清空选择" => "Clear Selection",
        "请在正文浮窗输入修改要求" => "Enter your edits in the inline panel",
        "应用所选行" => "Apply Selected Lines",
        "拒绝" => "Reject",
        "操作历史" => "Action History",
        "本次运行 · 最近操作优先" => "This session · Newest first",
        "回滚" => "Roll Back",
        "对话" => "Chat",
        "改写" => "Rewrite",
        "仅本目录 · 多步骤至少调用 3 次；引用最多附 6 段；仅为可信目录开启规则，会发送根目录 MOYINK.md（≤8 KiB）。" => {
            "Folder only · Planning uses at least 3 requests. Up to 6 excerpts. Rules send MOYINK.md (≤8 KiB); enable only for trusted folders."
        }
        "手动引用 · @笔记.md　@{资料/}　@{选区}　@{#章节名}" => {
            "References · @note.md　@{folder/}　@{选区}　@{#heading}"
        }
        "清除本地索引" => "Clear Local Index",
        "关系图谱" => "Graph",
        "访问 Nexus ↗" => "Visit Nexus ↗",
        "请先完成当前 AI 请求或处理待确认的修改。" => {
            "Finish the current AI request or review pending changes first."
        }
        "名称、搜索词或目标文件.md" => "Name, search term or target.md",
        " · 仅本次有效" => " · This session only",
        "请先保存全部标签并完成当前编辑" => {
            "Save all tabs, close AI and PDF, and finish editing first."
        }
        "快照不可用，未更改当前工作区" => {
            "Snapshot unavailable. Workspace unchanged."
        }
        "已恢复工作区布局" => "Workspace restored",
        "已保存工作区布局" => "Workspace saved",
        "正文预绘制" => "Document prepaint",
        "最近解析" => "Last parse",
        "局部" => "Local",
        "全量" => "Full",
        "本地草稿（含编辑中）" => "Local drafts (including active edits)",
        "崩溃记录（新到旧）" => "Crashes (newest first)",
        "诊断目录不可用" => "Diagnostics folder unavailable",
        "新手引导" => "Getting Started",
        "查看引导" => "Show Guide",
        "诊断中心" => "Diagnostics",
        "生成本地摘要" => "Generate Local Summary",
        "复制摘要" => "Copy Summary",
        "仅在本机查看，不上传正文和路径" => {
            "Local only. No document text or paths are uploaded."
        }
        "欢迎使用墨页" => "Welcome to Moyink",
        "打开 Markdown 文件或目录。笔记保留在原位置，按 ⌘S 保存。" => {
            "Open a Markdown file or folder. Notes stay where they are. Press ⌘S to save."
        }
        "直接在正文中写作" => "Edit in Place",
        "点击段落编辑，按 Esc 恢复排版。选中文字后可加粗，输入 / 插入表格或公式。" => {
            "Click a paragraph to edit. Press Esc to preview. Select text to format it or type / to insert a table or equation."
        }
        "保留工作进度" => "Resume Your Work",
        "在设置的更新与维护中保存工作区快照，恢复标签、光标和分屏。快照不备份正文。" => {
            "Save a snapshot in Settings → Maintenance to restore tabs, cursors and splits. Snapshots do not back up text."
        }
        "按需使用 AI" => "AI When You Need It",
        "按 ⌘J 打开助手。发送前检查模型和范围，Agent 模式可发送目录内容。按 ⌘K 行内提问或改写。" => {
            "Press ⌘J for AI. Check the model and scope before sending: Agent can send folder contents. Press ⌘K to ask or rewrite inline."
        }
        "跳过" => "Skip",
        "上一步" => "Back",
        "开始写作" => "Start Writing",
        "下一步" => "Next",
        "尚未检查" => "Not checked yet",
        "检查更新" => "Check for Updates",
        "正在检查…" => "Checking…",
        "已是最新版本" => "Up to date",
        "重新检查" => "Check Again",
        "下载更新" => "Download",
        "正在下载并校验…" => "Downloading and verifying…",
        "正在校验安装包…" => "Verifying installer…",
        "显示安装包" => "Show Installer",
        "确认并打开安装包" => "Confirm and Open Installer",
        "重试检查" => "Retry Check",
        "发现新版本" => "Update available",
        "已校验" => "Verified",
        "无法获取更新，请检查 GitHub 连接" => {
            "Unable to check for updates. Check your GitHub connection."
        }
        "未找到稳定版本" => "No stable release found",
        "缺少版本号" => "Missing version",
        "版本号格式错误" => "Invalid version",
        "当前版本号无效" => "Invalid app version",
        "校验清单缺少安装包" => "Installer missing from checksum list",
        "安装包校验失败，已取消更新" => "Checksum mismatch. Update cancelled.",
        "当前架构请前往发布页下载" => "Download from Releases for this architecture",
        "无法定位更新目录" => "Update folder unavailable",
        "下载失败，请重试或前往发布页" => "Download failed. Retry or visit Releases.",
        "安装包不存在或已变化" => "Installer missing or changed",
        "安装包名称无效" => "Invalid installer name",
        "收起任务中心" => "Hide Tasks",
        "任务中心" => "Tasks",
        "暂停任务" => "Pause",
        "继续任务" => "Resume",
        "切换为提问" => "Ask",
        "切换为改写" => "Rewrite",
        "生成建议" => "Suggest",
        "发送问题" => "Ask",
        "开启跨段与多候选" => "Enable multiple suggestions",
        "✓ 跨段与多候选" => "✓ Multiple suggestions",
        "已暂停处理，远端仍可能计费" => {
            "Paused locally. Provider charges may continue."
        }
        "执行中" => "Running",
        "行内提问 · 仅附当前选区，不修改原文" => {
            "Ask about this selection without changing it"
        }
        "附选区与最近 6 轮行内问答 · 关闭即清除" => {
            "Selection and last 6 inline exchanges · Cleared on close"
        }
        "改写选区 · 仅发送以下原文和要求" => {
            "Rewrite selection · Sends only this text and your instructions"
        }
        "在光标处生成 · 仅发送要求" => "Generate at cursor · Instructions only",
        "改写中 · Esc 取消" => "Rewriting · Esc to cancel",
        "回答中 · Esc 取消" => "Answering · Esc to cancel",
        "正在加载图像" => "Loading image",
        "仅当前标签 · 选择一行执行对应步数，不删除图片附件" => {
            "Current tab only · Select a step. Image files are kept."
        }
        "撤销" => "Undo",
        "重做" => "Redo",
        "保留原文" => "Keep Original",
        "刷新模型" => "Refresh Models",
        "正在检查本地图片…" => "Checking local images…",
        "未命名笔记" => "Untitled Note",
        "发现上次未保存的草稿" => "Unsaved draft found",
        "稍后" => "Later",
        "丢弃草稿" => "Discard Draft",
        "将作为副本打开，不会覆盖原文件。" => {
            "will open as a copy. The original file will not be overwritten."
        }
        "最近帧耗时" => "Recent frames",
        "已备份草稿" => "Draft backed up",
        "草稿备份失败" => "Draft backup failed",
        "已恢复草稿副本" => "Draft recovered as a copy",
        "已自动保存" => "Autosaved",
        _ => s,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maintenance_and_assistant_are_bilingual() {
        for label in [
            "工作区快照",
            "恢复快照",
            "新手引导",
            "诊断中心",
            "自动下载稳定版",
            "任务中心",
            "清空问答",
            "开始写作",
        ] {
            ENGLISH.set(true);
            assert_ne!(tr(label), label);
            ENGLISH.set(false);
            assert_eq!(tr(label), label);
        }
    }
    #[test]
    fn language_follows_system_or_manual_override() {
        assert!(Language::System.english("en-US"));
        assert!(!Language::System.english("zh_Hans_CN"));
        assert!(Language::English.english("zh"));
        assert!(!Language::Chinese.english("en"));
    }
}
