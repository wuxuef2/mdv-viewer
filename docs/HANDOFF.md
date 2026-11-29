# 交接文档 / HANDOFF

> **这不是对外文档。** 它是给"下一轮会话"或未来自己的接力说明，所以中文单语，
> 不按 README 那套中英成对的规则维护。
> 最后更新：v0.2.0 发布完成后。

---

## 一分钟摘要

`mdv` 是一个 Rust + WebView2 的**轻量阅读器，用来读 agent 产出的东西**：Markdown 报告、
代码改动（diff）、日志和纯文本。定位是"vscode 太重"，所以拒绝编辑器和日志平台那类功能。

**v0.2.0 已经发布**（tag、GitHub Release、zip + sha256 全在）。
下一个大迭代是**分屏**：用户已批准，要单独发一版（v0.3.0），施工图在下面「分屏（v0.3.0）」一节。

---

## 现在的状态（开工前先核对）

```
仓库      git@github.com:wuxuef2/mdv-viewer.git   (public, MIT)
HEAD      main = v0.2.0 的 tag + 3 个纯文档提交（无代码差异），`git log -1` 看具体
提交数    以 `git rev-list --count HEAD` 为准（v0.2.0 发布时是 62；别在文档里写死，写完就过时）
标签      v0.1.0 -> 79a534d   v0.2.0 -> 056c663（都已推送）
测试      109 通过（core 83 + app 26），`cargo test` 干净
release   v0.2.0 已发布 https://github.com/wuxuef2/mdv-viewer/releases/tag/v0.2.0
          资产 mdv-v0.2.0-win64.zip (2,743,394 B, sha256 3311506918B2D872…) + .sha256
          本地与线上哈希一致，release 页匿名可访问
工作区    干净
```

规模：core 2960 行 / app 2131 行 / 前端 2373 行 / vendor 1.63 MB，release exe 3.75 MB。

**v0.2.0 里哪些结论是"真跑过"的**（不是"编译过了"）：

| 结论 | 怎么验证的 |
|---|---|
| 日志错误识别 | **release 二进制**打开 `reports/errors.log` 截图确认（不只是单测） |
| 快速打开含日志 | GUI：`Ctrl+P` 输入 `log` → 列表出现 `sample.log` → Enter 开成标签 |
| `Alt+←/→` | GUI：从 log 返回报告；另加临时 toast 确认按键确实到达页面 |
| `Ctrl+Shift+T` | 单测（栈去重/上限）+ GUI 关掉再恢复 |
| 拖放遮罩 | GUI 截图（含"默认隐藏"这条，抓出过一次 `hidden` 被 CSS 压掉的 bug） |
| 流式渲染没退化 | `scripts/live-test.ps1`：追加 6 段，屏幕不动，只出「↓ 6 条更新」 |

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
| 1 | **分屏** | 1 天+ | 报告 + diff 并排。**施工图在上面**，用户要求单独发一版（v0.3.0） |
| 5 | 打开文件对话框 | 1 小时 | 无命令行时的入口（拖放已经覆盖大半） |
| 7 | KaTeX 公式 | 半天 | 同 mermaid 路子 vendor 一个 gz |
| 8 | `@file:line` 引用可点击 | 半天 | 需先支持"读任意源文件" |
| 9 | 跨文件全文搜索 | 1 天 | 在收件箱里找"哪份报告提到 retry" |
| 10 | 导出 PDF | 半天 | |

已完成（v0.2.0，都已发布）：快速打开含日志、`Alt+←/→`、`Ctrl+Shift+T`、拖放、
日志里的脚本报错/错误堆栈/assert 识别。

**不建议做**：编辑器、diff 编辑/暂存、日志查询语言、聚合、云同步、协作批注。

---

## 分屏（v0.3.0）：现在一步都没做，这里是完整施工图

用户已批准做分屏，并明确"单独一个大迭代、单独一个版本"。**代码里目前没有任何分屏结构**
（`grep -i "pane|split"` 只有字符串切分），`App.diff: Option<DiffView>`（`main.rs:136`）
仍然是"整窗口模式"。下面把这些点全列出来，照着做，不要再现场摸。

### 第一步：`diff` 变成一种 `TabContent`（一个提交）

`app.diff` 现在有 6 个接入点，全在 `main.rs`，逐个收编：

| 位置 | 现在 | 收编成 |
|---|---|---|
| `:339` | `DiffView::load()` → `app.diff = Some(view)` | `TabContent::Diff(view)`，作为一个**标签**打开 |
| `:346` | diff 模式下不打开文件参数 | 删掉这个特判，标签照常开 |
| `:436` | diff 模式用 `spawn_debounced_recursive_all` 盯仓库根 | 监听器跟着标签走（diff 用 unfiltered，别的用 `markdown_only`） |
| `:457` | diff 模式**关掉单实例转发** | 不再关掉：交接来的文件就是普通标签 |
| `:529` | `DirChanged` 只 `diff.refresh()` 然后 `return` | 逐个 diff 标签 refresh，各自产 patch（没有 diff 标签就走原来的 inbox 刷新） |
| `:900` `open_js()` | 特判 `"tabId": 0`、无标签集 | 走统一标签分支，`tabId` 是真的 id |
| `:959` `window_title()` | 特判 repo 名 | 用标签标题，不再特判 |

`DiffView` 的接口够用，**不用改**：`blocks_html()` / `refresh() -> Option<Patch>` /
`summary()` / `repo` 字段。

`--diff` 的用户可见行为在这一步**应当完全不变**（标签条上多一个标签，正文一模一样）——
这就是这一步的验收标准：`mdv --diff` 截图与 v0.2.0 对比，再改一个文件看它自己刷新。

### 第二步：前端状态拆成 per-pane（一个提交，最费劲）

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

- `app.js:788` `document.body.classList.toggle("diff-mode", !!msg.diff)`
- `app.js:642` 大纲为空时的文案（diff 里"没有改动"与"没有标题"是两句话）
- `style.css:516`（放宽行宽）、`style.css:631`（diff 里隐藏收件箱）

### 第三步：布局与焦点（一个提交）

- 切分/合并：`Ctrl+\`（加一个工具栏按钮），分隔条拖拽；先固定 50/50 也能发
- 焦点：点哪半，键盘（`j/k`、`Ctrl+F`、`/`、`y`、`f`）就作用在哪半；`Ctrl+Tab` 只在该 pane 的标签里循环
- 标签条：先做"每 pane 一条标签条"（比"一条标签条 + 拖拽"简单得多）
- 新建/打开的入口（快速打开、收件箱、拖放、单实例转发）一律进**焦点窗格**

### 别忘的连带项

- `Alt+←/→` 的历史单元要加窗格维度（现在是 `(标签, 滚动比例)`，分屏后应是 `(窗格, 标签, 比例)`）
- `Ctrl+Shift+T` 恢复的标签进焦点窗格
- `live-test.ps1` 只覆盖单窗格；分屏改动后要**另外**手测"边写报告边看 diff"同时刷新
- 版本号：这是 v0.3.0，CHANGELOG 里另起一节，不塞进 v0.2.0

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
2. **做分屏，按上面"分屏（v0.3.0）"那张施工图走**：diff 进窗格 → per-pane 状态 → 布局与焦点，
   一个提交一步，第一步的验收是"`--diff` 行为与 v0.2.0 逐像素一致"
3. 分屏之后的高性价比小口子：打开文件对话框、KaTeX、`@file:line` 可点击、跨文件搜索、导出 PDF
4. 发下一版时注意：`scripts/publish.ps1` 的**发布那一步在本机会卡住**（构建/打包/推送正常），
   发布用 `scripts/release-payload.py` + 两条 `curl`（`docs/PUBLISHING.md` 有完整命令和原因）
