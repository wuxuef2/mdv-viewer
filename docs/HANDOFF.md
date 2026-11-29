# 交接文档 / HANDOFF

> **这不是对外文档。** 它是给"下一轮会话"或未来自己的接力说明，所以中文单语，
> 不按 README 那套中英成对的规则维护。
> 最后更新：v0.2.0 发布准备完成时，59 个提交。

---

## 一分钟摘要

`mdv` 是一个 Rust + WebView2 的**轻量阅读器，用来读 agent 产出的东西**：Markdown 报告、
代码改动（diff）、日志和纯文本。定位是"vscode 太重"，所以拒绝编辑器和日志平台那类功能。

现在是 **v0.2.0**：代码和 tag 都已就绪，**只差 GitHub Release 这个对象**（需要 token，
见 `docs/PUBLISHING.md`）。

---

## 现在的状态（开工前先核对）

```
仓库      git@github.com:wuxuef2/mdv-viewer.git   (public, MIT)
HEAD      `git log -1`：v0.2.0 的 tag 指向的那个提交
提交数    61
标签      v0.1.0 -> 79a534d   v0.2.0 -> 本轮发布提交
测试      109 通过（core 83 + app 26）
release   v0.2.0 工件本地已生成 dist/mdv-v0.2.0-win64.zip（GitHub Release 待发布）
工作区    干净
```

⚠️ **v0.2.0 的 GitHub Release 还没建**：`git tag v0.2.0` 已推、`dist/` 里的 zip 和
sha256 已生成、`docs/RELEASE-v0.2.0.md` 已写好。缺的只是"建 Release + 传附件"这两步，
它们必须走 GitHub API（SSH key 做不到）。两条路：
`docs/PUBLISHING.md` 的路线 A（网页点两下）或路线 B（`GITHUB_TOKEN` + 脚本）。

规模：core 2960 行 / app 2131 行 / 前端 2373 行 / vendor 1.63 MB，release exe 3.75 MB。

---

## 仓库结构地图

| 路径 | 职责 |
|---|---|
| `crates/core/src/block.rs` | Markdown → 顶层块（html + 内容哈希 + 大纲） |
| `crates/core/src/patch.rs` | 块级增量 diff → `keep/del/ins` + 列表项嵌套 `inner` |
| `crates/core/src/diff.rs` | 统一 diff 解析 + 渲染（表格、双行号、词级标记） |
| `crates/core/src/plain.rs` | 纯文本/日志渲染（行、分块、级别、时间戳、错误进大纲） |
| `crates/core/src/doc.rs` | 一个 Markdown 文档的装载与重载 |
| `crates/core/src/watch.rs` | 防抖监听；`markdown_only` 与 unfiltered 两个变体 |
| `crates/app/src/main.rs` | 窗口、事件循环、IPC、标签、App 状态（~1000 行） |
| `crates/app/src/diffview.rs` | `mdv --diff`：调 git、合成未跟踪文件、增量刷新 |
| `crates/app/src/plainview.rs` | 日志 tab：只读尾部 8MB、重载产 patch |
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
| 读报告 | `mdv report.md`、收件箱、快速打开、拖放 | 多标签、大纲、流式渲染、跟随模式 |
| 读代码改动 | `mdv --diff [--staged] [--path]` | 双行号、词级高亮、未跟踪文件、实时刷新 |
| 读日志/纯文本 | `mdv app.log`、快速打开、链接跳转、拖放 | 级别着色、**脚本报错/堆栈/assert 识别**、错误进大纲、尾部 8MB 截断 |
| 查找 | `Ctrl+F` 或 `/` | 计数、Enter/Shift+Enter 跳转 |
| 后退/前进 | `Alt+←` / `Alt+→` | 历史是 (标签, 滚动比例)，含大纲/脚注跳转 |
| 恢复标签 | `Ctrl+Shift+T` | 栈深 20，已开/已删的条目跳过 |
| 拖放 | 把文件拖到窗口 | 文件夹→里面最新的报告；只收 md/纯文本/文件夹 |
| 主题 | 工具栏 ☀/☾ | 自动/浅色/深色，烘进页面无闪烁 |
| 语言 | 工具栏 自动/中文/EN | 两份字典 |
| 链接 | 报告内点击 | 外链→浏览器、相对→新标签、锚点→滚动 |
| 复制 | 代码块悬停 ⧉、`y` 引用选区、行号点击 | 剪贴板 + toast |
| 单实例 | 再开 `mdv x.md` | 转发到已开窗口，61ms |

---

## 未完成清单（按性价比）

| # | 缺口 | 成本 | 备注 |
|---|---|---|---|
| 1 | **分屏** | 1 天+ | 报告 + diff 并排。**要先做前置重构**，见下节。用户明确要求"单独一个大迭代、单独一个版本" |
| 5 | 打开文件对话框 | 1 小时 | 无命令行时的入口（拖放已经覆盖大半） |
| 7 | KaTeX 公式 | 半天 | 同 mermaid 路子 vendor 一个 gz |
| 8 | `@file:line` 引用可点击 | 半天 | 需先支持"读任意源文件" |
| 9 | 跨文件全文搜索 | 1 天 | 在收件箱里找"哪份报告提到 retry" |
| 10 | 导出 PDF | 半天 | |

已完成（v0.2.0）：快速打开含日志、`Alt+←/→`、`Ctrl+Shift+T`、拖放、日志里的
脚本报错/错误堆栈/assert 识别。

**不建议做**：编辑器、diff 编辑/暂存、日志查询语言、聚合、云同步、协作批注。

---

## 分屏的前置障碍（重要，别直接开干）

`diff` 现在**不是标签，而是整个窗口的模式**：`App.diff: Option<DiffView>`，
存在时前端把 `body` 加上 `diff-mode`，标签集为空。

所以"报告 + diff 并排"做不到，除非先做两步：

1. **把 diff 变成一种 `TabContent`**（现在只有 `Markdown` / `Plain` 两种，见 `main.rs` 的 `Tab`）
2. **前端把单实例状态拆成 per-pane**：`els`(26 处) `outline`(19) `activeTab`(9) `stick`(8)
   `docPath`(6) `pending`(5) `lastInput`(3) `tabScroll`(3)，共 79 处引用

第 1 步之后就能并排"两个东西"了，建议按这两步各一个提交，别一次性改完。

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

---

## 验证方法

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"   # cargo 不在默认 PATH
cargo test                        # 期望 109 通过（83 + 26）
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
  单个字符，`$text.Replace('c','a')` 会把整份文档的 c 换成 a（AGENTS.md 就被这样毁过一次，
  靠 `git checkout --` 救回来）。批量改文档用编辑器，或先 `if ($pair -is [array])` 判断。
- **本轮还踩过**：`git add -A` 把临时提交信息文件一起加进了提交（本地仓库没有 gitignore 它），
  所以提交信息文件写到 `%TEMP%`，或者 `git add <具体文件>`。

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
2. **把 v0.2.0 的 GitHub Release 补上**（只差建 Release + 传附件，见 `docs/PUBLISHING.md`；
   需要用户给一个 `repo` 权限的 PAT，或让用户点两下）
3. 然后做**分屏**——用户已经明确说这是"一个大迭代、单独一个版本"，
   按"diff 进窗格 → per-pane 状态 → 布局与焦点"三步走（见上面"前置障碍"）
4. 分屏之后的高性价比小口子：打开文件对话框、KaTeX、`@file:line` 可点击、跨文件搜索、导出 PDF
