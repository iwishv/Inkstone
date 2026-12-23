<p align="center">
  <img src="./Inkstone.png" width="144" alt="墨页应用图标">
</p>

<h1 align="center">墨页 · Inkstone</h1>

<p align="center">一款原生 macOS Markdown 编辑器，支持段落编辑、目录管理和离线 LaTeX 公式排版。</p>

## 构建与运行

Rust + GPUI + pulldown-cmark。不使用浏览器、WebView、本地服务器或 JavaScript。
在本目录下运行：

    make prepare-tex TECTONIC=/absolute/path/to/tectonic
    make test-tex
    cargo run --locked

首次准备需要联网，路径指向独立 Tectonic 可执行文件（本机测试版 0.17.0），不要使用 shell 包装脚本。
prepare-tex 只编译仓库中的 smoke.tex 来预取资源。更新宏包时同步修改 preamble.tex 和 smoke.tex。

在本机生成带临时签名的应用（仅供本机开发测试）：

    make app
    open target/墨页.app

首次构建需要网络、Rust 和 macOS Command Line Tools。使用 GPUI 的 runtime_shaders 功能。
独立测试解析和文件读写：

    cargo test --manifest-path core/Cargo.toml

## 编辑与保存

点击正文或标题直接编辑。移动光标可展开所在的粗体、斜体、删除线、行内代码和链接标记，移出后即时折叠。标题在行首显示井号。双击选词，三击选段。

正文回车拆段，Shift+回车段内换行，段首退格或段尾 Delete 合并相邻正文段落。拖动或 Shift+点击可跨段选择，⌘A 在正文中全选全文。复制保留 Markdown 原文。⌘Z / ⌘⇧Z 支持跨段撤销和重做，打开另一份笔记时清空历史。

按 Esc 结束编辑，或点击其他段落继续。点击「源码」可一次编辑全文，使用空行分隔段落。
⌘O 打开文件，⌘S 保存，⌘E 切换源码。已有文件停笔约 2 秒后自动保存。原文件被外部修改、删除或不可写时，自动保存暂停，请用 ⌘S 另存。

编辑期间每 0.5 秒检查一次更改，包含未命名笔记。恢复草稿以明文存放在 `~/Library/Application Support/Inkstone/Recovery/`，保存成功或明确放弃后清除。异常退出后，下次启动可恢复最近一份草稿为未命名副本，按 ⌘S 选择保存位置；选“稍后”会保留草稿。最后一次备份后的输入可能丢失。

⌘F 查找 Markdown 原文，⌘⌥F 展开替换。Aa 区分大小写，.* 启用正则表达式（替换时可用 $1 等捕获组）。命中的段落临时显示原文。⌘G / ⌘⇧G 前后定位，Esc 关闭，回到正文后 ⌘Z 撤销整次替换。

即时编辑时，⌘B 加粗、⌘I 斜体、⌘K 插入链接并选中网址。选中单行文字后，浮动工具栏还提供删除线和行内代码。

⌘⇧O 打开工作区，⌘⇧B 显示或隐藏侧栏。切换「文件 / 大纲」或按 ⌘⇧L 查看大纲，点击标题跳转。启动会重新打开上次选择的目录。
目录树显示普通文件夹和 .md、.markdown、.txt 文件，跳过隐藏项和符号链接。外部更改后点击刷新。
点击目录名选择根目录；选择子目录后可在其中新建笔记或文件夹。选择文件后在同级新建。
底部可改名或移到系统废纸篓。移动整个目录会包含未显示的文件，根目录不允许移动。
保存已有文件会更新该文件。建议先用测试笔记。若外部文件内容发生变化，保存时会要求另选位置。

## 表格、列表与媒体

点击单元格直接编辑，Tab / Shift+Tab 前后切换，回车向下移动，末行回车追加一行。粘贴多行文本时换行写作 `<br>`，竖线自动转义。

点击列表条目编辑，回车延续列表，点击任务框切换完成状态。新输入的表格或列表会出现预览，点击预览进入结构化编辑。

点击图片或公式可在原位修改 Markdown，预览随输入更新。图片使用本地路径，相对路径以笔记所在目录为准。

## 公式排版

正文中的 `$...$` 和 `$$...$$` 由 Tectonic 在受限进程内离线排版，
预载 amsmath、amssymb、bm、mathtools。每个公式独立编译，不共享宏定义或编号。
编译期间、缺少字体或编译失败时显示简化版本。

## 窗口回归测试

在 macOS 上运行 `INKSTONE_LAYOUT_TEST=README.md cargo run --locked --features layout-test`。
独立窗口自动放大、还原和调整大小，检查编辑中的正文宽度。普通打包不包含此测试入口。
