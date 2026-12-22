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

点击段落进入原文编辑，按 Esc 恢复排版。点击「源码」可一次编辑全文，使用空行分隔段落。
⌘O 打开文件，⌘S 保存，⌘E 切换源码。没有自动保存。

⌘⇧O 打开工作区，⌘B 显示或隐藏目录。启动会重新打开上次选择的目录。
目录树显示普通文件夹和 .md、.markdown、.txt 文件，跳过隐藏项和符号链接。外部更改后点击刷新。
点击目录名选择根目录；选择子目录后可在其中新建笔记或文件夹。选择文件后在同级新建。
底部可改名或移到系统废纸篓。移动整个目录会包含未显示的文件，根目录不允许移动。
保存已有文件会更新该文件。建议先用测试笔记。若外部文件内容发生变化，保存时会要求另选位置。

## 公式排版

原生版按段落而不是按单个标记切换。正文中的 `$...$` 和 `$$...$$` 由 Tectonic 在受限进程内离线排版，
预载 amsmath、amssymb、bm、mathtools。每个公式独立编译，不共享宏定义或编号。
点击段落编辑原始 Markdown。编译期间、缺少字体或编译失败时显示简化版本。表格内仍使用基础排版。

## 窗口回归测试

在 macOS 上运行 `INKSTONE_LAYOUT_TEST=README.md cargo run --locked --features layout-test`。
独立窗口自动放大、还原和调整大小，检查编辑中的正文宽度。普通打包不包含此测试入口。
