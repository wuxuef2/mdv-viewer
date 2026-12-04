# 交接文档 / HANDOFF

> **这不是对外文档。** 它是给"下一轮会话"或未来自己的接力说明，所以中文单语，
> 不按 README 那套中英成对的规则维护。
> 最后更新：v0.4.0 发布前——导航（文件树键盘、跳标题、粘性标题、可点引用、日志错误刻度）、阅读舒适度（缩放 / 折行 / 查找选项）、会话恢复，以及此前的草稿模式与文件关联。

---

## 一分钟摘要

`mdv` 是一个 Rust + WebView2 的**轻量阅读器，用来读 agent 产出的东西**：Markdown 报告、
代码改动（diff）、日志和纯文本、以及源码文件。定位是"vscode 太重"，所以拒绝编辑器和日志平台那类功能。

**v0.3.0 已经发布**（tag、GitHub Release、zip + sha256 全在）。这一版包含「源码阅读」
和「diff 变成标签」两件事。
之后又落了六个小需求（未发版）：标签右键的「复制路径 / 相对路径 / 打开所在目录」（手势和名字都跟
VS Code 一致）、`Ctrl+P` 接受任意完整路径、裸跑 `mdv` 回到上次打开的文件/文件夹、侧栏收件箱改成文件树并把快速打开做成模糊搜索、`Ctrl+N` 新建文件 + 草稿模式（mdv 第一次会写盘）、`mdv --register` 登记成 .md 的打开方式。
下一个大迭代仍是**分屏**：用户已批准，要单独发一版（v0.4.0），施工图在下面「分屏（v0.4.0）」一节。

---

## 现在的状态（开工前先核对）

```
仓库      git@github.com:wuxuef2/mdv-viewer.git   (public, MIT)
HEAD      main = v0.4.0 的内容（v0.3.0 之后 10 个提交：导航 + 阅读舒适度 + 会话恢复三块新功能，
          加上之前的标签右键、完整路径、回到上次目标、文件树、草稿模式、文件关联），`git log -3` 看具体
标签      v0.1.0 -> 79a534d   v0.2.0 -> 056c663   v0.3.0 -> 7570301   v0.4.0 -> 355cfa7（都已推送）
提交数    以 `git rev-list --count HEAD` 为准（v0.3.0 发布时是 68；别在文档里写死，写完就过时）
release   v0.4.0 已发布 https://github.com/wuxuef2/mdv-viewer/releases/tag/v0.4.0
          资产 mdv-v0.4.0-win64.zip (2,799,749 B, sha256 842477374CF26404…)
          + 同名 .sha256；回下载的 zip 与 dist/ 逐字节相同，release 页匿名可访问
          发法：scripts/release-payload.py v0.4.0 + 两次 curl（POST /releases、上传资产），
          脚本 publish.ps1 的发布步骤仍然会卡住，别再用它
工作区    干净
```

规模（下面是 v0.3.0 发布时的量，这一轮又加了约 250 行，没重新逐文件数）：core 3685 行 /
app 2635 行 / 前端 2771 行 / vendor 1.63 MB，release exe 3.76 MB
（冷启动中位数仍是 217ms，5 次实测；二进制比 v0.2.0 的 3.75MB 多了约 14KB）。

**v0.2.0 里哪些结论是"真跑过"的**（不是"编译过了"）：

| 结论 | 怎么验证的 |
|---|---|
| 日志错误识别 | **release 二进制**打开 `reports/errors.log` 截图确认（不只是单测） |
| 快速打开含日志 | GUI：`Ctrl+P` 输入 `log` → 列表出现 `sample.log` → Enter 开成标签 |
| `Alt+←/→` | GUI：从 log 返回报告；另加临时 toast 确认按键确实到达页面 |
| `Ctrl+Shift+T` | 单测（栈去重/上限）+ GUI 关掉再恢复 |
| 拖放遮罩 | GUI 截图（含"默认隐藏"这条，抓出过一次 `hidden` 被 CSS 压掉的 bug） |
| 流式渲染没退化 | `scripts/live-test.ps1`：追加 6 段，屏幕不动，只出「↓ 6 条更新」 |

**v0.3.0 里哪些结论是"真跑过"的（源码阅读）**：

| 结论 | 怎么验证的 |
|---|---|
| 源码标签 | GUI：`mdv crates/core/src/plain.rs` 截图确认语法色、行号、大纲栏隐藏；滚轮下滚后新块同样被着色（懒着色生效） |
| 其他语言 | GUI：`web/app.js` 是 JS 语法色；`scripts/publish.ps1` 没有语法，平铺但带行号 |
| 行号即引用 | GUI：点 `block.rs` 第 8 行行号，剪贴板为 `@crates/core/src/block.rs:8`，并弹「已复制引用」 |
| 快速打开与转发 | GUI：`Ctrl+P` 列表里出现 `block.rs` 等源码并能打开；`mdv web/app.js` 转发后进程数仍为 1 |
| 超长与截断 | GUI：14.9MB 的 `.rs` 显示「文件太大，省略了后面的 10.2 MB」，开头正常渲染 |
| 边改边读 | GUI：打开 `.rs` 后追加 40 行 → `rev 1` + 「↓ 1 条更新」，滚动位置不动 |

v0.3.0 的另一半（diff 变成标签）在当时那个提交里验证过：`mdv --diff report.md` 两个标签、
`Ctrl+Tab` 跨内容类型、`Alt+←` 从 diff 回报告、转发文件加成第三个标签且进程数仍为 1、
仓库改动实时刷新让 rev 到 1 且大纲出现新 hunk 分组。

**未发布这一轮里哪些结论是"真跑过"的**：

| 结论 | 怎么验证的 |
|---|---|
| 标签右键菜单 | GUI：右键标签弹出「复制路径 / 相对路径 / 打开所在目录」，WebView2 自带菜单没有跟着弹（截图确认） |
| 复制路径 | GUI：剪贴板先塞哨兵值，点菜单项后变成 `C:/…/viewer/reports/reading.md`，并弹「已复制文件路径」 |
| 打开所在目录 | GUI：菜单项触发后 `EnumWindows` 里出现 `CabinetWClass :: reports - 文件资源管理器`；临时 `eprintln!` 打出实参 `explorer "/select,C:\…\reports\reading.md"`（诊断已删除） |
| 粘贴完整路径 | GUI：`Ctrl+F` 后按 `Ctrl+P`（查找栏那条路），`Ctrl+V` 粘 `C:\…\web\i18n.js`（扫描根之外），列表出现唯一一行 `i18n.js | C:/…/web`，Enter 开成标签且面包屑是该绝对路径；另加 core 单测覆盖绝对/相对/带引号/带尾空格/`..`/目录→最新报告/图片拒绝 |
| 回到上次的目标 | GUI：①在 `reports` 裸跑 → 配置写入 `last = …\reports`；关掉后从仓库根裸跑 → 打开 `reports/reading.md`、收件箱也是 reports；②`mdv reports\demo.md`（走单实例转发）→ 配置写入那个文件；关掉后从 `crates/core` 裸跑 → 打开 `demo.md`。**注意** 本机 `%LOCALAPPDATA%\mdv` 不可写，配置落到 exe 同级 `target\debug\mdv-config.json` |
| 新建文件 | GUI：侧栏 `+` → 粘 `message-to-colleague` → Enter → 目录里出现 `message-to-colleague.md`（0 字节）、新标签自动进草稿模式（按钮变「完成」、大纲栏隐藏） |
| 草稿保存 | GUI：粘入一段中文 Markdown → 2s 后磁盘文件内容逐字一致（含 CJK）；`Ctrl+E` 后渲染成 h2 + 列表，面包屑按钮变回「编辑」；草稿里再粘一行后**点树里的另一个文件** → 切走前已写入磁盘、新文件正常渲染 |
| 未保存标记 | GUI：草稿里粘一个字符后 300ms 截图，面包屑出现「未保存」（accent 色），自动保存后消失 |
| 双击 .md（注册表布局） | GUI/Shell：把 `register_plan` 的命令原样用 pwsh 重放（Medium IL），再 `cmd /c start "" sample.mdvtest` 走 ShellExecute → mdv 带着该文件启动、标题 `assoc probe — mdv`、面包屑 `sample.mdvtest`、内容渲染（截图）；说明 ProgID/命令/`OpenWithProgids`/`SupportedTypes` 的形状是对的 |
| `--register` 的 argv | 单测（`args_for`：`/ve`、`/d` 里的引号是一个 argv、`REG_NONE` 空值、delete 两种形式）；`--register` 的**成功路径本环境跑不了**：DSH 沙箱把子进程降到 Low IL，`reg add` 一律拒绝访问（同一命令在 pwsh 里成功），失败路径已验证会打印并 exit 1 |
| 无黑框 | GUI：`Start-Process` 启动后 EnumWindows 里**没有任何 ConsoleWindowClass**；`mdv --help` / `--version` 在终端里照常出字 |
| 引用可点 | GUI：`refs.md` 里 `sample.rs:4`（行内代码）和正文里的 `sample.rs:1` 都渲染成 accent 色的链接；`http://example.com:8080/x` 和 `12:30` 没有变成引用；点 `sample.rs:4` → 新标签打开 `sample.rs` 并停在那一行（截图），`a.ref` 的点击只发一次 `open-ref` |
| 粘性标题 | GUI：DESIGN.md 按两下 `d`，面包屑下方出现 `mdv — a Markdown reader… › 1. Too heavy…`；日志/源码/diff 里不出现（截图对比） |
| 跳标题 | GUI：`Ctrl+Shift+O` 输入 `arch` 只剩两条（`5. Architecture L123`、`6.7 Sidebar… L188`），Enter 跳到该标题 |
| 文件树键盘 | GUI：`Ctrl+Shift+E` → 三次 ↓ 把光标移到 README.zh-CN.md（`.sel` 环），正文不滚动；`^+e` 不再误触草稿模式（曾因为 Ctrl+E 判断没排 Shift 而踩到） |
| 缩放 | GUI：`Ctrl+=` → toast「缩放 110%」、全页变大、配置里 `zoom: 110`；再按 → 120；`Ctrl+0` 回 100 |
| 折行 | GUI：`Alt+Z` → 配置 `wrap: true`，工具栏 ↵ 点亮 |
| 查找选项 | GUI：`Ctrl+F` 输入 `the` 后 `Alt+C`+`Alt+W`，两个按钮点亮、计数变 `1 / 132` |
| 日志刻度 + F8 | GUI：200 行日志里 3 个 ERROR + 2 个 WARN → 滚动条右缘 5 根刻度；F8 依次跳到 37 / 60（toast 报行号），位置游标不会卡在同一个刻度上 |
| 会话恢复 | GUI：`mdv refs.md sample.rs` → 配置写出 `session: [refs.md, sample.rs]`；杀进程后裸跑 → 两个标签都回来 |
| 文件树 | GUI：从左侧栏展开 `crates` → `core` → `src`（三层），点 `inbox.rs` 开成源码标签、面包屑是 `crates/core/src/inbox.rs`、该行高亮；新建一个根目录文件 → 树自动出现该行并带未读点（截图两次） |
| 模糊快速打开 | GUI：`Ctrl+P` 粘 `plrs` → 命中 `plain.rs` / `build.rs` / `single.rs` / `plainview.rs`，命中字符高亮、目录显示为 root 相对路径 |

---

## 仓库结构地图

| 路径 | 职责 |
|---|---|
| `crates/core/src/block.rs` | Markdown → 顶层块（html + 内容哈希 + 大纲） |
| `crates/core/src/patch.rs` | 块级增量 diff → `keep/del/ins` + 列表项嵌套 `inner` |
| `crates/core/src/diff.rs` | 统一 diff 解析 + 渲染（表格、双行号、词级标记） |
| `crates/core/src/plain.rs` | 纯文本/日志渲染（行、分块、级别、时间戳、错误进大纲） |
| `crates/core/src/code.rs` | 源码渲染（同一套行网格、不套日志语义、块上带语法名） |
| `crates/core/src/doc.rs` | 一个 Markdown 文档的装载与重载 |
| `crates/core/src/watch.rs` | 防抖监听；`markdown_only` 与 unfiltered 两个变体 |
| `crates/app/src/main.rs` | 窗口、事件循环、IPC、标签、App 状态（~1000 行） |
| `crates/app/src/diffview.rs` | `mdv --diff`：调 git、合成未跟踪文件、增量刷新 |
| `crates/app/src/plainview.rs` | 日志/源码 tab：日志读尾部 8MB、源码读开头 4MB，重载产 patch |
| `crates/app/src/i18n.rs` | Rust 侧文案 + 语言/主题偏好持久化（进程级单例） |
| `crates/app/src/web.rs` | 把 `web/*` 内联进页面；解压 hljs/mermaid |
| `web/app.js` | 全部前端逻辑：块渲染、锚定、跟随、标签、查找、diff 着色 |
| `web/i18n.js` | 前端字典 + `T()`/`TF()` + 静态文案替换 |
| `web/theme.js` | 主题解析（`auto` 只有浏览器看得见）与按钮 |
| `web/style.css` | 全部样式（深浅两套 CSS 变量） |

---

## 已实现的功能（入口）

| 功能 | 入口 | 说明 |
|---|---|---|
| 读报告 | `mdv report.md`、文件树、快速打开、拖放 | 多标签、大纲、流式渲染、跟随模式 |
| 读代码改动 | `mdv --diff [--staged] [--path]` | 双行号、词级高亮、未跟踪文件、实时刷新 |
| 读日志/纯文本 | `mdv app.log`、快速打开、链接跳转、拖放 | 级别着色、**脚本报错/堆栈/assert 识别**、错误进大纲、尾部 8MB 截断 |
| 读源码 | `mdv src/main.rs`、快速打开、拖放 | 行号可点（复制 `@path:line`）、语法着色（按块、接近视口才染）、实时刷新、源文件不上日志色、读开头 4MB |
| 查找 | `Ctrl+F` 或 `/` | 计数、Enter/Shift+Enter 跳转 |
| 后退/前进 | `Alt+←` / `Alt+→` | 历史是 (标签, 滚动比例)，含大纲/脚注跳转 |
| 恢复标签 | `Ctrl+Shift+T` | 栈深 20，已开/已删的条目跳过 |
| 拖放 | 把文件拖到窗口 | 文件夹→里面最新的报告；只收 md/纯文本/源码/文件夹 |
| 主题 | 工具栏 ☀/☾ | 自动/浅色/深色，烘进页面无闪烁 |
| 语言 | 工具栏 自动/中文/EN | 两份字典 |
| 链接 | 报告内点击 | 外链→浏览器、相对→新标签、锚点→滚动 |
| 复制 | 代码块悬停 ⧉、`y` 引用选区、行号点击（日志/源码/diff） | 剪贴板 + toast |
| 新建文件 / 草稿 | **Ctrl+N**（或侧栏「文件」右边的 +）→ 输名字回车 | 在建到**扫描根**；自动补 `.md`；重名则打开不清空；建好即进草稿模式 |
| 草稿模式 | **Ctrl+E** 或面包屑上的「编辑 / 完成」 | 原文 Markdown 在 textarea 里；`Ctrl+S` 保存、停手 1.2s 自动保存；只有 Markdown 标签能写，日志/源码/diff 不行 |
| 跳到标题 | **Ctrl+Shift+O**：边打边过滤大纲，Enter 跳到那一段 | 大纲已在内存里，过滤在前端做；每行右侧是行号 |
| 粘性标题 | 滚动时当前标题钉在面包屑下方（父级可点） | 只在 Markdown 里显示：日志/源码/diff 的大纲是「一行一个」，钉住的不是「小节」 |
| 引用可点 | 报告里的 `path:line` 是链接，点了开文件并定位 | 行内代码/表格/正文都认，`pre` 里不认，`http://host:8080` 不算；解析顺序 扫描根 → 文档目录 → cwd |
| 日志错误刻度 | 滚动条右缘的红色/琥珀刻度 + **F8 / Shift+F8** 逐个跳 | 刻度位置由真实行位置量出来（不是按行号比例），点击跳到那一行 |
| 缩放 | **Ctrl+= / Ctrl+- / Ctrl+0**，80–200%，记在配置里 | `webview.zoom()` 全页缩放；WebView2 的浏览器加速键本来就关了，不会双重缩放 |
| 代码折行 | **Alt+Z** 或工具栏 ↵，记在配置里 | 默认关（保持原始列宽）；只影响 `pre` 代码块 |
| 查找选项 | **Alt+C / Alt+W / Alt+R**（区分大小写 / 全词 / 正则） | 全词只在两端是单词字符时加 `\b`；正则写错显示「正则无效」 |
| 会话恢复 | 裸跑 `mdv` 把上次开着的所有标签打开 | 存在配置 `session` 里；文件被删就跳过；`last` 仍作为单目标兜底 |
| 最近文件 | `Ctrl+P` 空查询先列最近读过的（最多 8 个） | 存在配置 `recent` 里，绝对路径，重复打开只前移不重复 |
| 双击 .md | `mdv --register`（`--unregister` 撤销，`--ext` 换后缀） | 写 `HKCU\Software\Classes`（ProgID + 打开命令 + `OpenWithProgids`），不需要管理员；登记运行它的那个 exe；有 `UserChoice` 时只进「打开方式」，要用户点一次「始终使用」 |
| 文件树 | **左侧栏**：点目录展开、点文件打开 | 一次列一层，任意深度；目录在前按名排序；报告未读打点；磁盘变化自动重列；源码/日志同样是行 | 绝对路径 + 相对扫描根的路径（都是正斜杠；根之外退回绝对路径，根自身给 `.`）；`explorer /select,` 打开并选中文件；仓库标签指向仓库本身 |
| 文件树 | 左侧栏，点目录展开、点文件打开 | 一次列一层（任意深度）；目录在前、按名排序；报告"上次看过之后又改过"打未读点；磁盘变化（防抖后）自动重列；源码/日志同样是行 |
| 回到上次的目标 | 裸跑 `mdv`（不带任何参数） | 存的**是目标不是解析结果**：上次给的是文件夹就还是文件夹（→里面最新的报告），给的是文件就是文件；收件箱与快速打开的根跟着走 |
| 单实例 | 再开 `mdv x.md` | 转发到已开窗口，61ms |

---

## 未完成清单（按性价比）

| # | 缺口 | 成本 | 备注 |
|---|---|---|---|
| 1 | **分屏** | 1 天+ | 报告 + diff 并排。**施工图在上面**，用户要求单独发一版（v0.4.0） |
| 5 | 打开文件对话框 | 1 小时 | 无命令行时的入口。**大半已被"粘完整路径"覆盖**：对话框现在只剩"不记得路径、要在树里点"这一种场景 |
| 7 | KaTeX 公式 | 半天 | 同 mermaid 路子 vendor 一个 gz |
| 8 | `@file:line` 引用可点击 | 半天 | 前置的"读任意源文件"**已完成**；剩下把渲染出来的引用变成可点跳转 |
| 9 | 跨文件全文搜索 | 1 天 | 在文件树/快速打开之外，找"哪份报告提到 retry" |
| 10 | 导出 PDF | 半天 | |

已完成（v0.2.0）：快速打开含日志、`Alt+←/→`、`Ctrl+Shift+T`、拖放、
日志里的脚本报错/错误堆栈/assert 识别。

已完成（v0.3.0）：源码阅读（行号引用、语法着色、实时刷新、头部截断）、diff 变成标签。

已完成（未发布）：右键标签的「复制路径 / 相对路径 / 打开所在目录」（VS Code 的手势和位置）、`Ctrl+P` 接受任意完整路径、裸跑 `mdv` 回到上次打开的文件/文件夹、侧栏从收件箱改成**文件树**并把快速打开做成它的模糊搜索、`Ctrl+N` **新建文件 + 草稿模式**（唯一会写盘的功能）、`mdv --register` **文件关联**（双击 .md 打开，同时不再闪控制台黑框）。

**不建议做**：编辑器、diff 编辑/暂存、日志查询语言、聚合、云同步、协作批注。

---

## 分屏（v0.4.0）：第一步已完成，接着做第二、三步

用户已批准做分屏，并明确"单独一个大迭代、单独一个版本"。

**进度**

| 步骤 | 状态 | 提交 |
|---|---|---|
| ① `diff` 变成一种 `TabContent` | ✅ 完成 | `feat(app): a repository view is a tab` |
| ② 前端状态拆成 per-pane | ⬜ 未开始 | |
| ③ 布局与焦点 | ⬜ 未开始 | |

### 第一步做完之后现在的样子（别再"顺手改回去"）

- `App.diff` 字段**已删除**：`--diff` 只是"打开一个 `TabContent::Diff` 标签"（`App::open_diff`）
- `mdv --diff`（不带文件）→ 只有 diff 一个标签；`mdv --diff report.md` → 两个标签。
  "不带参数就打开最新报告"这条**只在没有 `--diff` 时**生效，否则会凭空多出一个标签
- 单实例转发**不再**在 diff 模式下关闭：`mdv other.md` 把文件加成另一个标签
- 标签名与窗口标题是 `<label> · <仓库名>`（`DiffView.title`，由 `repo_name()` 生成），
  两个仓库视图不再同名
- diff 标签**不进** `closed` 栈：仓库视图不是文档，恢复它没有意义
- `DirChanged` 现在做两件事：刷新**所有** diff 标签（只有可见的那个推 patch，其余只更新内部状态），
  再刷收件箱。监听器二选一：没有 diff 标签 → 盯扫描根（只看 md）；有 → 每个 diff 标签盯自己的
  仓库（全部扩展名），两者不叠加，避免同一次保存跑两遍 `git diff`
- 前端这一步**一行没改**：`open()` 仍然按 payload 里有没有 `diff` 来切 `body.diff-mode`，
  所以切到 diff 标签时收件箱隐藏、切回报告时又出现
- 已验证（截图 + 进程数）：Ctrl+Tab 跨内容类型、`Alt+←` 从 diff 回到报告、
  单实例转发后进程数仍为 1、diff 标签实时刷新（`rev 1`，新增 hunk 分组出现在大纲里）

### 第二步：前端状态拆成 per-pane（下一步，最费劲的一步）

现在这些是模块级单例，共 79 处引用：

| 变量 | 引用数 | 备注 |
|---|---|---|
| `els` | 26 | 当前窗格的块节点 |
| `outline` | 19 | 当前窗格的大纲 |
| `activeTab` | 9 | 要变成"哪个窗格显示哪个标签" |
| `stick` | 8 | 跟随状态 per-pane |
| `docPath` | 6 | |
| `pending` | 5 | 「↓ N 条更新」计数 per-pane |
| `lastInput` | 3 | |
| `tabScroll` | 3 | 已经按标签存，**保留** |

做法：`makePane()` 工厂返回 `{ els, outline, stick, pending, ... }`，配 `let panes = [pane0]`
和 `let focus = 0`；函数多一个 `pane` 参数。**不要**复制粘贴出两套逻辑。

同时把三处 body 级的 diff 判断降级成**窗格级**（`diff-mode` 从 `<body>` 挪到 pane 元素上）：

- `web/app.js`：`document.body.classList.toggle("diff-mode", !!msg.diff)`
- `web/app.js`：大纲为空时的文案（diff 里"没有改动"与"没有标题"是两句话）
- `web/style.css`：`body.diff-mode .prose`（放宽行宽）、`body.diff-mode #tree`（隐藏文件树）

### 第三步：布局与焦点（一个提交）

- 切分/合并：`Ctrl+\`（加一个工具栏按钮），分隔条拖拽；先固定 50/50 也能发
- 焦点：点哪半，键盘（`j/k`、`Ctrl+F`、`/`、`y`、`f`）就作用在哪半；`Ctrl+Tab` 只在该 pane 的标签里循环
- 标签条：先做"每 pane 一条标签条"（比"一条标签条 + 拖拽"简单得多）
- 新建/打开的入口（快速打开、文件树、拖放、单实例转发）一律进**焦点窗格**

### 别忘的连带项

- `Alt+←/→` 的历史单元要加窗格维度（现在是 `(标签, 滚动比例)`，分屏后应是 `(窗格, 标签, 比例)`）
- `Ctrl+Shift+T` 恢复的标签进焦点窗格
- `live-test.ps1` 只覆盖单窗格；分屏改动后要**另外**手测"边写报告边看 diff"同时刷新
- 版本号：这是 v0.4.0，CHANGELOG 里另起一节，不塞进 v0.3.0

---

## 关键决策与理由（别推翻重来）

1. **没有前端构建步骤**：没有 npm、没有 bundler，`web/*` 用 `include_str!` 内联。
   vendored 的只有 mermaid 和 highlight.js（都是 gz 内嵌）。
2. **两份 i18n 字典**：`web/i18n.js`（前端）+ `crates/app/src/i18n.rs`（Rust 要吐的字）。
   缺键时界面显示键名本身，故意让缺口可见。
3. **highlight.js 而不是 syntect**：+50KB vs +1MB；跑在已有的 WebView 里。
4. **查找用 CSS Custom Highlight API 而不是 `<mark>`**：增量 patch 会重写文本节点，
   插进 DOM 的标记会被下一次更新冲掉。
5. **diff 里词级标记与语法高亮共存**：先收集 `.dw` 的字符区间 → 去掉包裹 → 整行着色 →
   按区间把标记重新套回去（`markRanges`/`applyRanges`）。
6. **日志级别按令牌判定**，不是搜词：行首 64 列内第一个级别词决定级别；行中**大写**的
   错误词可以提升为 Error；小写的不算（否则 `--ignore-shader-error=1` 会被误标红）。
7. **错误识别的三层顺序（别调换）**：大写错误词 → 行首显式级别词 → `bad_shape()` 的
   形状判断。中间那层**刻意压过**形状：`WARN` 里引用一句 `permission denied` 仍然是警告，
   否则真实日志会一片红。形状表（`PREFIXES`/`PHRASES`/`ExitCode`）只放**短语和前缀**，
   绝不放裸词——日志里全是在*谈论*错误的句子（"0 errors found"）。
   顺带一个已知的既有行为：行首 64 列内的级别词（哪怕小写）会定级，所以
   `Errors: 0` 这类统计行仍会显示成错误；`3 passed, 1 failed` 同理。动之前先想清楚。
8. **堆栈行是"延续"不是新错误**：`plog-trace` 负责标记，`plog-trace-err` 负责"属于上面
   那条错误"的染色；`after_error` 状态**跨块传递**（traceback 会跨 120 行的块边界）。
   帧不进大纲，否则一个 traceback 能淹掉整个大纲。
9. **打开文件的四条路径收敛成一个 `reveal` 闭包**（open / open-link / OpenPaths / reopen）：
   以后再加入口也走它，别复制那 8 行推送。
10. **只读尾部 8MB**：读 400MB 只为看最后一屏是错的取舍。
11. **配置三级候选路径**：`%LOCALAPPDATA%\mdv\config.json` → exe 同级 → 当前目录。
    本机沙箱里第一级写不进去（`os error 3`），会落到 exe 同级，这是**预期行为**。
12. **主题偏好烘进页面**（`web::page()` 里替换 `//{{THEME_PREF}}`），否则启动会闪一下；
    标题栏由前端回传 `resolved-theme` 给 Rust 调 `window.set_theme`。
13. **JSON 配置向后兼容**：所有字段 `#[serde(default)]`，旧配置（只有 `lang`）能直接读。
14. **`hidden` 属性管不住 CSS 里的 `display`**：作者样式会压过 UA 的 `[hidden]{display:none}`，
    `#dropzone` 因此一度常驻在每一帧上。凡是带 `display` 的浮层都要补
    `#x[hidden]{display:none}`（`#find` 早就这么写了）。
15. **源码不是日志**：`mdv-core::code` 和 `plain` 只共享行网格，**不共享任何日志判断**
    （代码里的 `ERROR` 不是错误行，`at ...` 不是堆栈帧，行首 `[...]` 不当时间戳）。
    源码读**开头** 4MB（日志读尾部 8MB），因为源码有用的部分在开头。
    着色在前端：每块 120 行整块 highlight，再把 HTML 按行拆开、重开被换行切断的 span
    （`splitHighlighted`），多行注释才不掉色；只对接近视口的块做，大文件才不会卡。
16. **行号即引用**：`code`/`plain` 的行号 `<a class="dno plno">` 点一下就复制
    `@<docPath>:<line>`（`docPath` 是当前标签的路径）；diff 的行号仍从 `tr.dataset.file`
    取仓库相对路径。两者共用 `.dno` 的点击处理，靠有没有 `tr` 区分。
17. **右键标签就是 VS Code 的手势**：用户明确要求"操作尽量跟 vscode 一致"，所以「复制路径 /
    复制相对路径 / 打开所在目录」放在**标签右键菜单**里，连顺序都照 VS Code。别再把它做成面包屑
    按钮或另造快捷键；菜单项名字也照 VS Code（英文 `Copy Path` / `Copy Relative Path` /
    `Reveal in File Explorer`）。菜单作用于**右键的那个标签**而不是当前标签，id 找不到时
    **什么都不做**、不回落当前标签（对错文件下手比没反应更糟）。标签上的 `contextmenu` 才
    `preventDefault`，正文里的右键仍保留 WebView2 的复制/粘贴菜单。
    "相对"是**相对扫描根**：`relative_to_root` 先 `absolute_path` 两边再 `strip_prefix`（裸启动的
    根是 `.`，粘贴进来的标签是绝对路径，不归一化就会悄悄退回绝对形式），根之外给绝对路径而不是
    `..` 串，根自身给 `.`；面包屑用的是同一个函数，所以菜单复制的就是屏幕上的那串。

18. **"哪些路径能开"只有一份定义**：`mdv-core::inbox::is_displayable`，拖放和快速打开都用它；
    `newest_markdown`（目录→最新报告）也在 core，`resolve_query_path(query, base)` 是"快速打开
    的一条查询当路径解"的唯一入口，带单测。路径行永远排在列表第一，`same_file`（canonicalize）
    负责去重，所以同一个文件不会开成两个标签——绝对路径来自粘贴，相对路径来自扫描目录。
19. **裸跑 `mdv` = 复现上一次的"参数"**：存的是**目标**（用户在命令行给的文件或文件夹；裸跑时是
    当前目录），不是"最终打开的那个文件"。所以 `mdv some-folder` 记住的是文件夹，下次仍是
    "里面最新的报告"，而不是被冻结在昨天那份；收件箱和快速打开的根也随之落回去。
    三条边界别改：①有参数时参数优先，`last` 只被**写**不被**读**；②`--diff` 单独用不读 `last`
    （HANDOFF 早就定过"不带参数就打开报告"只在没有 --diff 时生效）；③单实例转发**前**就把显式
    参数写进 `last`（转发出去的文件也算"上次打开"），但裸跑转发**不写**（那只是把窗口拿到前面）。
    记住的路径不存在了就退回"当前目录最新报告"并把 `last` 改成当前目录。
    存储上放在语言/主题同一个 `config.json` 的 `last` 字段（`skip_serializing_if` 省掉空值，
    `serde(default)` 让旧配置照读）：一个文件一个写者，比再开一份带自己候选路径的文件更不容易出错。
20. **侧栏是文件树，快速打开是它的搜索框**：收件箱（按时间倒序的报告平铺列表）已经删除，连同
    `mdv-core::entries`/`Entry`/`scan_markdown`。树**按层懒加载**（`inbox::children` + `children` IPC），
    所以任意深度都能浏览、而启动不付一次深扫的代价；磁盘变化时 Rust 只推 `window.mdv.treeStale()`，
    由前端重问**已加载**的目录——展开状态在前端，Rust 不该知道 UI 状态。「当前文档」高亮和未读点的清除
    是前端用 `msg.relPath` 本地做的（rel 就是树节点的键），所以打开一个文件不再触发一次树推送。
    快速打开是**模糊子序列**（`fuzzy_score`）：词首 +8、连续 +6、大小写一致 +1、命中落在文件名里 +10；
    贪心从左往右取位置，这些位置就是高亮用的字符下标。`inbox::match_paths` 现在还要收 `labels`
    （root 相对、正斜杠），所以高亮下标和调色板画的确实是同一个字符串。
21. **mdv 会写盘的只有一处：Markdown 草稿**。`new-file` 在某扫描根下建 `name.md`（自动补扩展名、重名就打开绝不截断），
    `save` 只接受 **Markdown 标签**的路径（日志/源码/diff 一律拒绝，它们在这里是拿来读的）。
    草稿开着的时候前端**丢弃该标签的 patch**（textarea 是唯一真相），退出时先保存再发 `resync` 重新渲染；
    切标签/关窗口都不会丢：输入停下 1.2s 自动保存，切走前也会保存。
    DESIGN 的非目标从「不编辑 Markdown」改成「不做富文本编辑」——这是产品边界的改变，用户明确要的。
    还有个已知取舍：草稿开着时如果别的东西改了这个文件，退出草稿写入的是你手上的版本（后写者胜），没有合并。

22. **文件关联**：`--register` 只写 `HKCU\Software\Classes`（每用户、免管理员），走 `reg.exe` 而不是引入 winreg 依赖；
    真正做的事是「登记 ProgID + 打开命令 + 每个后缀的 OpenWithProgids」，**默认处理程序只在没有 UserChoice 时才写**
    （Win8 之后那枚哈希应用无权写，硬写会被系统改回去）。SHChangeNotify 用一句手写 extern 声明，不引绑定库。
    顺带解决了控制台黑框：mdv 是控制台程序（`--help`/`--register` 要出字），从资源管理器启动时用
    `GetConsoleProcessList` 判断控制台是不是自己独占的，是就 `ShowWindow(SW_HIDE)`，终端里的不碰。
    **DSH 沙箱里验证不了写注册表**：工具进程是 Medium IL，但它启动的进程是 **Low IL**（`whoami /groups` 里是
    `Mandatory Label\Low`），Low IL 下跑 `reg add` 一律「拒绝访问」——所以本轮是用 pwsh（Medium）把计划里的命令原样
    重放、再用 `cmd /c start` 走 ShellExecute 验证的端到端；`--register` 自己的成功路径只能由用户在正常桌面里跑。
    本轮已按同一份计划在用户机器上真正写了一遍：exe 放在 `%LOCALAPPDATA%\Programs\mdv\mdv.exe`（与 Release 里的 6234514E… 同哈希），
    10 个注册表操作全成功，`SHChangeNotify(SHCNE_ASSOCCHANGED)` 通知 shell，`cmd /c start sample.md` 直接拉起窗口；
    Explorer 随即自己补了 `FileExts\.md\UserChoiceLatest = mdv.Markdown`，也就是 Windows 认了这个默认程序。
23. **导航三件套**：`Ctrl+Shift+O` 的过滤在前端（大纲本来就在内存里，几条到几十条，不值得一次 IPC）；
    粘性标题只在 **Markdown** 里显示——日志/源码/diff 的大纲是「一行一个」，钉住的会是噪音；
    它的位置用 `#pinbar`（`position: sticky` + 负 margin）浮在正文上，不占布局，所以跳动时会重新算 `pinned` 偏移。
24. **引用解析**：`open-ref` 依次试 扫描根 → 文档目录 → cwd，找到第一个存在的文件；找不到就 toast。
    前端链接化（`linkifyRefs`）挂在 `decorate()` 上，所以增量 patch 新增的块自动带上；
    `pre` 里不链接化是刻意的：围栏里的路径是文本。行定位靠 `open_js` 里多发的 `lineStarts`（每块的首末行），
    源码/日志则直接用 `.plno[data-line]`。
25. **缩放与折行进配置**（`zoom` / `wrap`），会话与最近文件同理（`session` / `recent`）。
    这些是「下次打开还想保持」的偏好，和 `lang`/`theme` 一类；写配置的时机是变更时，不加定时器。
    `zoom` 越过 `webview.zoom()` 是因为全页缩放才是读中文该有的行为，浏览器自己的 Ctrl+± 早就被关了（会双重缩放）。

---

## 验证方法

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"   # cargo 不在默认 PATH
cargo test                        # 期望 144 通过（100 + 44）
node --check web/app.js
node --check web/i18n.js
node --check web/theme.js
cargo build --release             # 同时验证 rc.exe 图标生成
```

**照现有 fixture 手测**（都已在仓库里）：

| 文件 | 验证点 |
|---|---|
| `reports/demo.md` | 表格、Go 代码块语法色、引用块 |
| `reports/sample.log` | 级别着色、时间戳淡化、错误下面的栈行染色 |
| `reports/errors.log` | **脚本报错/堆栈/assert 识别**：python traceback、pytest `E`、rust panic、node、shell、powershell、go panic、`exit status 2` |
| `reports/link-test.md` | 外链/相对 md/相对 log 三种链接行为 |
| 任意 `.rs`（本仓库源码） | 源码标签：语法色、行号点击复制、大纲栏隐藏、滚动到哪里染到哪里 |
| `scripts/publish.ps1` | 没有语法的语言（PowerShell）是**平铺**的：有行号、不上色 |

**真实日志**（用户机器上，非仓库资产）：
`C:\Users\huangwenjun\Documents\我的POPO\{log_old_0.txt, log_old_3.txt, ClientLog-26-11-25@20.52.34-#18980.txt}`

---

## 环境坑（每一个都真实浪费过时间）

- **PowerShell 5.1 的双引号 here-string 会吃掉内层引号**：`@"..."@` 里带 `"` 的
  Python/Rust 代码会被改坏。改用 `@'...'@`（字面量）或 `.Replace()` 单引号形式，
  或者把脚本写成 `.py` 文件再执行（最稳）。
- **`git commit -m $msg` 遇到含引号的消息会被拆成多个参数**。写成文件再 `git commit -F`。
- **Python 文本模式 `write_text` 会把 `\n` 变 `\r\n`**。要逐字节比对就用 `read_bytes`/`write_bytes`。
  `scripts/apply_cmtmap.py` 现在比较时会剥掉行尾 `\r`，但那之后别再用文本模式改文档。
- **`%LOCALAPPDATA%\mdv` 在本机沙箱不可写**；配置会落到 `target\debug\mdv-config.json`。
  测试时别把断言绑死在 LOCALAPPDATA。
- **测试不要写系统临时目录**（`PermissionDenied`），写到 `target/plain-test`。
- **构建前必须杀掉 mdv**，否则 `cargo build` 报 `failed to remove mdv.exe`。
- **启动 GUI 必须重定向 stdio**，否则调用它的 shell 会挂住（`Start-Process -RedirectStandardOutput`）。
- **截图用 `PrintWindow(hwnd, hdc, 2)`**（`PW_RENDERFULLCONTENT`）；`SetForegroundWindow`
  经常失败，直接截屏会抓到别的窗口。`PrintWindow` 也可能返回旧画面，**关键结论要抓两次确认**。
- **键盘输入**：先 `AttachThreadInput` 抢前台，再 `AppActivate`，再**点一下输入框**
  （WebView 子窗口不会自动获得焦点），最后 `SendKeys`。否则按键会发给别的程序。
- **中文 Windows 的 IME 会吃掉第一次 Enter**：`SendKeys` 打出英文查询词时可能正处于拼音
  输入态，第一次 Enter 只是上屏候选（`quickInput` 的 keydown 里 `isComposing` 会主动让路，
  这是对的）。自动化测试里要**连按两次 Enter**。
- **PowerShell 里别对"字符串数组"直接索引**：`$pair[0]` 在 `$pair` 是 **string** 时拿到的是
  单个字符，`$text.Replace('c','a')` 会把整份文档的 c 换成 a。**这条已经踩过两次**（第二次是
  `@(@('Everything...', '...'))` 少写一层括号，于是把整份 AGENTS.md 的每个 E 换成了 v），
  两次都靠 `git checkout -- <file>` 救回来。批量改文档用编辑器，或先 `if ($pair -is [array])` 判断，
  或者干脆别在 PowerShell 里做字符串替换——这一轮的文档改动大量用了 `edit` 工具，那才是安全的路。
- **SetCursorPos 不产生输入消息**：只设光标位置再 `mouse_event` 点击，Chrome/WebView2 仍按
  自己记的旧位置命中，点击会"随机失灵"。必须先 `SetCursorPos` 再发一次**相对移动**
  （`mouse_event(MOUSEEVENTF_MOVE, 1, 0, ...)`）让页面收到 mousemove，然后按下/抬起。
- **右键会弹出 WebView2 自带的菜单**（正文区域；标签上已被 `preventDefault` 挡掉）：自动化点错
  位置很容易点到里面的"另存为"，弹出**模态**对话框，之后所有点击都发给它、mdv 看起来"完全
  没反应"（PrintWindow 照旧输出旧画面）。用 `EnumWindows` 找标题含"另存为"的窗口发 `WM_CLOSE`
  即可；排查 GUI 自动化失败时**先查有没有这层模态窗口**。
- **PowerShell 5.1 的 `Set-Content -Encoding utf8` 会写 BOM**：用它写提交信息文件，`git commit -F`
  的标题第一个字符就变成 U+FEFF。用
  `[System.IO.File]::WriteAllText($p, $s, (New-Object System.Text.UTF8Encoding($false)))`。
- **本轮还踩过**：`git add -A` 把临时提交信息文件一起加进了提交（本地仓库没有 gitignore 它），
  所以提交信息文件写到 `%TEMP%`，或者 `git add <具体文件>`。
- **DSH 文件沙箱下 WebView2 起不来**：进程秒退，stderr 是 `WebView2 error HRESULT(0x8000FFFF)`。
  WebView2 的浏览器/渲染进程之间走命名管道，沙箱禁止；`WEBVIEW2_USER_DATA_FOLDER` 指到工作区
  也没用。GUI 验收必须在 danger-full-access（或普通桌面）下跑，这不是 mdv 的 bug。
- **验证滚动不用抢键盘**：`SetForegroundWindow` 经常失败，`SendKeys` 会发给别的窗口；
  把鼠标移到窗口内容区，发 `mouse_event(MOUSEEVENTF_WHEEL)` 就能让页面滚动，可靠得多。
  截图仍按老规矩 `PrintWindow(hwnd, hdc, 2)` 抓两次。
- **PowerShell 字符串里 `$var?` 会被当成变量名**：`"$upload?name=$name"` 展开成 `=name`，
  curl 于是报 `URL rejected: Bad hostname`（上传 v0.3.0 附件时踩的）。写查询串用
  `"${upload}?name=$name"`，或者直接字符串拼接。

---

## 约定（摘要自 AGENTS.md）

- 注释、提交信息、开发者诊断：**英文**
- 对外文档：**英文为主 + `*.zh-CN.md` 成对**
- 界面文案：**中英双语，缺一不可**
- 测试数据（中文字符串、CJK 断言）：**中文**
- 提交：Conventional Commits，`type(scope): 小写祈使句`，一个功能点一个提交
- 约束：二进制 < 5MB、冷启动 < 350ms（都是实测，不是断言）

---

## 建议的下一轮起点

1. **先 `cargo test` + `git log -3` 核对状态**（上面"现在的状态"那一段）
2. **继续分屏，从第二步（per-pane 状态）开始**：第一步已在 `feat(app): a repository view is a tab`
   落地并验证过，第二步不动 Rust，只动 `web/app.js`；第三步是布局与焦点
3. 分屏之后的高性价比小口子：打开文件对话框、KaTeX、`@file:line` 可点击、跨文件搜索、导出 PDF。
   源码阅读已经落地；如果下一步想加强它，最划算的是**符号大纲**（按语言抓 `fn`/`class`/`def`
   这类行），但那需要每种语言各写一小段判断和对应的单测，别在一个提交里顺手做
4. 发下一版时注意：`scripts/publish.ps1` 的**发布那一步在本机会卡住**（构建/打包/推送正常），
   发布用 `scripts/release-payload.py` + 两条 `curl`（`docs/PUBLISHING.md` 有完整命令和原因）
