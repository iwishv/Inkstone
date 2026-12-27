# 墨页 Inkstone 贡献者手册

欢迎贡献代码、测试、文档和问题复现。第一次参与，可以先看[开发流程](#开发流程)，提交前对照 [Commit 规范](#commit-规范)和 [PR 模板](#pr-模板)自查。

本手册约定后续贡献的写法和评审方式，历史提交无需改写。当前 GitHub Actions 检查构建和测试，分支名、提交信息及 PR 说明由贡献者和评审者核对。

## 开发流程

1. **描述问题。** 先查已有 Issue 和 PR。报告缺陷时提供系统版本、Inkstone 版本或提交号、最短复现步骤、预期和实际结果。使用可公开的最小样例。小修正可以直接提 PR。
2. **确定范围。** 改动笔记格式、存储路径、授权方式或引入大型依赖前，先在 Issue 里说明使用场景、兼容性和备选方案。
3. **从最新的 `main` 建分支。** 示例假设你有仓库写权限。使用 Fork 时，将自己的仓库设为 `origin`，从上游同步 `main`，推送到自己的分支。
4. **实现并验证。** 一个 PR 解决一个问题。将无关重构、格式化和依赖升级拆开。修复缺陷时，优先写出修复前失败、修复后通过的测试。
5. **提交并发起 PR。** 目标分支选择 `main`，说明如何验证。按评审反馈修改后，重新运行受影响的检查。

```sh
git clone https://github.com/iwishv/Inkstone.git
cd Inkstone
git switch main
git pull --ff-only origin main
git switch -c fix/editor-scroll
```

分支名建议用 `类型/简短英文描述`，例如 `feat/clipboard-math`、`docs/contributing`。不要向 `main` 强制推送，也不要改写他人共享分支的历史。

## Commit 规范

每次提交只表达一个可以独立说明、验证和回退的改动。相关实现、测试和文档可以放在同一提交中。

### 标题

采用 Conventional Commits 的基本格式。类型用小写英文，范围可省略，半角冒号后留一个空格。描述优先使用中文，以动词开头，写明对象和结果。建议一行不超过 72 个字符，末尾不加句号。

```text
<type>(<scope>): <描述>
<type>: <描述>
```

| 类型 | 使用场景 | 示例 |
| --- | --- | --- |
| `feat` | 新增用户可用的功能 | `feat(agent): 支持通过浏览器授权 OpenAI` |
| `fix` | 修复错误行为 | `fix(math): 修复粘贴独立 LaTeX 公式后仍显示源码的问题` |
| `perf` | 提升性能或减少资源占用 | `perf(editor): 复用中文单字排版结果以减少滚动卡顿` |
| `refactor` | 保持外部行为不变的代码调整 | `refactor(storage): 提取版本目录解析逻辑` |
| `test` | 补充或修正测试 | `test(live): 覆盖中文输入法选词后的撤销操作` |
| `docs` | 文档和示例 | `docs: 添加贡献者手册` |
| `style` | 只调整代码格式 | `style(ui): 统一布局代码缩进` |
| `build` | 依赖、构建或打包 | `build(linux): 将 PDFium 打入 AppImage` |
| `ci` | 自动化检查与发布工作流 | `ci: 增加 Windows 构建检查` |
| `chore` | 其他维护工作 | `chore: 清理过期的开发脚本` |
| `revert` | 回退已有提交 | `revert(editor): 回退段落高度估算调整` |

范围优先使用模块名，如 `editor`、`live`、`math`、`agent`、`research`，平台专属问题可用 `linux`、`windows` 或 `macos`。不要用“更新代码”“修复 bug”“最终版”作为描述。

### 正文与关联问题

简单改动只需标题。复杂改动在标题后空一行，说明原行为、原因、取舍和验证方法。回退提交要注明原提交号和回退原因。以下编号仅作示例。

```text
perf(editor): 减少快速滚动时重复的中文字体匹配

长文档滚动时，相同汉字会反复遍历候选字体。
按字形属性复用单字结果，在字体库变化时清空缓存。

验证时使用相同字体、窗口尺寸和文档，对比帧间隔并检查换行位置。

Refs: #123
```

- 仅关联问题时用 `Refs: #123`。合并后应自动关闭问题时，在 PR 描述中写 `Closes #123`。
- 如果旧版配置、文档或接口将无法继续使用，在标题冒号前加 `!`，并在正文末尾写明 `BREAKING CHANGE:`、受影响范围、迁移和回退步骤。示例标题为 `feat(storage)!: 调整笔记历史目录结构`。
- 合并时若使用 Squash，最终提交标题也遵循上述格式。

### 提交前检查

```sh
git status --short
git add -p
# 新文件需另用 git add 加上明确的文件路径
git diff --cached --check
git diff --cached
git commit -m "fix(editor): 修复拖动滚动条时段落位置跳动的问题"
git push -u origin HEAD
```

检查暂存区是否混入凭据、真实笔记、个人路径、调试日志、安装包或 `target/` 产物。示例中的标题和文件范围应换成本次实际改动。

## 开发与验证

使用 Rust stable，命令在仓库根目录执行。桌面依赖和离线资源见 [README 的跨平台说明](README.md#跨平台开发状态)与[源码构建说明](README.md#从源码构建)。Ubuntu 依赖清单见 [Desktop checks](.github/workflows/desktop.yml) 的 Linux desktop dependencies 步骤。

| 改动 | 本地验证 |
| --- | --- |
| 只改文档 | 预览 Markdown，检查相对链接、示例命令和暂存差异 |
| Markdown 解析或文档读写 | 先跑下方内核测试，再跑应用测试。内核入口是 `src/document/mod.rs` |
| 应用逻辑或 UI | 执行下方应用检查、构建和测试，启动应用复现关键操作 |
| PDF、公式或系统集成 | 在应用测试之外运行相关专项检查，说明使用的平台和外部资源 |
| 性能 | 用 Release 构建对比同一场景，记录文档规模、字体、窗口尺寸、操作、采样次数和结果 |

下列命令与桌面 CI 的主要 Rust 步骤一致。仅开发内核时可以先运行第一条，无需启动图形界面。

```sh
cargo +stable test --locked --manifest-path core/Cargo.toml
cargo +stable build --locked --all-targets --features layout-test
cargo +stable build --locked
cargo +stable test --locked
```

日常调试使用 `cargo run --locked`。测量滚动、输入或启动速度时使用 `cargo run --release --locked`。报告性能时区分模拟和手动操作，给出优化前后数据和仍有卡顿的情况。

### 专项检查

以下命令按改动选择。先按 [运行环境说明](README.md#windows--linux-运行环境)准备 PDFium、Tectonic 和离线缓存。常规测试会跳过标为 `ignored` 的用例。

```sh
# PDF 批注往返与原文件保护，先设置 INKSTONE_PDFIUM
cargo test --locked portable_pdf_roundtrip -- --ignored

# 离线公式渲染
cargo test --locked offline_math -- --ignored

# 窗口布局检查，需要图形桌面。此处使用 POSIX shell 语法
INKSTONE_LAYOUT_TEST=README.md cargo run --locked --features layout-test
```

[Desktop checks](.github/workflows/desktop.yml) 在 macOS、Windows 和 Ubuntu 上执行内核测试、应用检查、构建、应用测试及 PDFium 专项测试。编译 `layout-test` 只验证代码能编译。涉及窗口、输入法、剪贴板或滚动的修改，还需在可用平台上实测，在 PR 中列出未验证的平台和原因。

### 什么时候会运行 CI

| 操作 | Desktop checks 行为 |
| --- | --- |
| 推送功能分支 | 等创建 PR 后再检查。需要提前检查时，在 Actions 中手动运行 |
| 创建 PR、重新打开或更新代码 | 运行三平台检查，同一 PR 有新提交时取消旧任务 |
| 仅改 `README.md`、`CONTRIBUTING.md` 或 `docs/` | 跳过自动桌面检查，仍需自行预览并检查链接 |
| 合并到 `main` | 普通双亲合并会核对成功 PR 的测试快照。文件树完全相同时复用结果 |
| 直接推送、Squash、Rebase 或无法核实 PR 结果 | 对涉及代码的变更执行完整检查 |
| 推送版本标签 | 只触发对应的安装包工作流，保留构建、测试及校验步骤 |

桌面检查和安装包按平台、架构分别缓存 Rust 依赖。首次运行、切换工具链或依赖变化后可能需要重新编译。为后续 PR 准备主分支缓存，涉及依赖清单、锁文件、`compat/`、Rust 工具链、Cargo 配置或桌面检查工作流本身的合并仍会在 `main` 完整构建。需要强制执行全套检查时，在 Actions 中选择 **Desktop checks → Run workflow**。

修改合并判定逻辑后，可在仓库根目录执行 `bash tests/ci/reuse-desktop.sh`，使用临时 Git 仓库验证复用规则。

## 代码与数据保护

- **模块边界。** 保持 `src/document/` 可独立测试。平台差异尽量收在 `src/platform/` 或对应平台实现中。沿用周边 Rust 风格，只格式化本次改动涉及的代码。
- **编辑可靠性。** 涉及文本偏移或选择区时，覆盖中文、组合字符、表情和多行粘贴。涉及写盘时，用临时副本验证保存、重开、撤销和失败恢复，检查原文件是否完整。
- **界面响应。** 避免在渲染和输入路径中同步执行网络请求、外部程序或大文件读写。增加缓存时交代容量上限、失效条件和内存影响。
- **依赖与许可。** 说明新增依赖的用途、许可和平台影响。依赖解析发生变化时提交对应的 `Cargo.lock` 或 `core/Cargo.lock`。修改 `compat/` 下的第三方代码时保留许可，记录上游版本、补丁理由和验证方式，参见 [cosmic-text 补丁说明](compat/cosmic-text/INKSTONE.md)。
- **授权与隐私。** 不在代码、日志、截图或测试样例中放入 API Key、授权码、会话令牌或真实用户数据。沿用系统凭据存储。AI 测试优先使用模拟服务，例如 [视觉接口测试样例](tests/fixtures/mock-vision.py)。涉及外发内容时，说明发送了哪些数据、发往哪里、由哪个用户操作触发。
- **敏感问题。** 发现凭据泄露时先撤销或轮换凭据，再私下联系维护者处理历史记录。安全问题请通过私密渠道报告，公开 Issue 和 PR 中不要附带可利用细节或敏感样本。

## PR 模板

标题遵循 Commit 标题格式。以下内容可直接复制到 PR 描述，删除无关项。提交前勾选实际完成的检查，未执行的项目写明原因。

```markdown
## 目的与关联问题
- 原有行为、预期结果和复现步骤
- 关联 Issue

## 改动与影响
- 主要改动和取舍
- 受影响的平台、文件格式、配置或数据权限
- 兼容性、迁移和回退方法

## 验证
- [ ] 已检查暂存差异，未包含敏感内容和构建产物
- [ ] 已运行相关测试，命令与结果如下
- [ ] 已在目标平台手动验证，步骤与结果如下
- 界面截图或性能对比（如适用）
- 未验证项、原因及已知风险
```

## 评审与发布

评审时先按 PR 中的步骤复现，再检查数据完整性、跨平台行为、测试覆盖和回退方案。反馈应指向具体代码或可复现行为，区分阻塞问题与可选建议。合并前解决阻塞问题并确认相关 CI 通过；若有无关失败，记录原因和维护者的处理决定。

普通贡献无需改版本号或推送发布标签。维护者可手动运行 [Desktop installers](.github/workflows/release.yml) 试打包。正式发布前按 [README 发布说明](README.md#打包与发布)核对版本、构建结果和安装包。推送 `v*` 标签会触发发布工作流，请勿用正式标签测试打包。
