<p align="center">
  <img src="assets/icon-256.png" width="112" alt="mdv">
</p>

<h1 align="center">mdv</h1>

<p align="center">面向 agent 工作流的 Markdown 报告阅读器</p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

一个用 Rust 写的 Markdown 报告阅读器，专为「代码不再是手写的，但报告要自己读」这个新工作方式做的。

不再开 VS Code，但每天要读几十份 agent 产出的 Markdown —— mdv 就是那台阅读终端。

![多标签 + 大纲导航](docs/screenshot-tabs.png)

## 它解决什么

| 你的痛点 | mdv 的做法 |
|---|---|
| 为读 2000 字启动一个 1GB 的编辑器 | 独立小窗口，冷启动 217ms |
| agent 正在写，页面要么不刷新要么乱跳 | **块级 + 列表项级增量渲染 + 滚动锚定**，边写边读不闪不跳 |
| 读到一半被自动刷新拽走 | 距底才跟随；你一往上滚就停，只提示「↓ N 条更新」 |
| 一份报告几千行找不到位置 | 左侧**大纲**随滚动高亮，点击跳转 |
| 一天十几份报告，不知道哪些没看 | 左侧**收件箱**按时间倒序列出，未读打橙点 |
| 几份报告来回对照 | **多标签**，各自记住阅读位置 |
| 报告里有流程图、时序图 | **mermaid 直接渲染**，语法错误时降级成源码 |
| agent 说"报告写好了" | `mdv report.md` **直接塞进已开的窗口**（61ms，不弹新窗） |
| 一条命令失败，吐出四千行输出 | **日志视图**：错误行染色、进大纲，堆栈行归到抛它的那条错误下面 |
| 报告讲得不够，还得看代码本身 | **源码文件直接开成标签**（`mdv src/main.rs`）：行号、语法着色、实时刷新 |
| 读完要回话，却要手打上下文 | 选中按 `y` → `@路径:行号` + 引用块进剪贴板 |

## 实测（2026-11，Windows 11 / Rust 1.100 / WebView2 158）

| 指标 | 数值 |
|---|---|
| 冷启动（进程启动 → 窗口句柄，5 次中位数） | **217 ms** |
| 二进制体积（release，LTO + strip，含 mermaid） | **3.76 MB** |
| 渲染一份 10 MB 日志 | **127 ms** |
| 二次启动转发（`mdv x.md` 交给常驻窗口） | **61 ms**，进程数始终为 1 |
| 常驻私有内存 | **233 MB**（mdv 主体 37 + WebView2 子进程 196） |
| 前端构建链 | 无（没有 npm / node_modules / bundler） |

**关于「轻」，把话说准**：比 VS Code 轻的是启动（秒 → 毫秒）、磁盘（400MB → 3MB）、心智负担（IDE → 一台阅读器）。

内存只轻 2–4 倍，不是数量级 —— 因为渲染交给了 Chromium（换来 mermaid、中文排版、文本选择都白送）。如果哪天内存是第一优先级，唯一有效的办法是换纯原生绘制（egui，30–70MB），代价是这些渲染能力全部重做。详见 `DESIGN.md` §4.3 与 §11.10。

mermaid 的 bundle 有 5.49MB，直接内联会让二进制翻几倍。这里是 **gzip 内嵌（1.59MB）+ 首次出现图表时才解压注入**，所以启动不受影响。

## 构建与运行

```powershell
cargo build --release
.\target\release\mdv.exe 报告.md
```

需要 Rust stable + MSVC 工具链；运行依赖系统自带的 WebView2（Win10/11 默认已有）。

编译 exe 图标会调用 Windows SDK 的 `rc.exe`（装了 Visual Studio 就有）；找不到会打一条 warning 并跳过，不影响构建。

**没有 npm，没有 node_modules，没有前端构建步骤。** 前端是三个静态文件（`web/index.html`、`web/app.js`、`web/style.css`），由 `include_str!` 内联进二进制。

### 用法

```powershell
mdv report.md                      # 打开一份
mdv a.md b.md c.md                 # 开三个标签
mdv src\main.rs                    # 打开一个源码文件
mdv reports\                       # 打开这个目录里最新的那份
mdv                                # 打开当前目录里最新的 .md
```

**单实例**：已经在运行时，再执行 `mdv other.md` 不会开新窗口，而是把文件加进现有窗口并切过去，然后自己退出（61ms）。这正是 agent 收尾时该调用的方式。

**快速打开**（`Ctrl+P`）在扫描根目录下按文件名或路径筛选，日志、纯文本和源码跟报告在同一个列表里：正在读的报告背后那份 `.log`、它讲到的那个 `.rs`，一次按键就能打开。

**把文件拖进窗口**就能开成标签，拖一个文件夹就打开里面最新的那份报告。只接受这个窗口真能显示的文件（Markdown、日志、纯文本、源码、文件夹），拖图片或压缩包会被忽略，而不是显示成一堆乱码。

**右键点标签**就是*复制路径*，位置和 VS Code 一致：把文件的绝对路径放进剪贴板，正斜杠形式，和 `@path:line` 引用一致，粘进聊天、资源管理器地址栏或终端都能用。它作用于你右键的那个标签，而不是当前正在读的那个——后台标签也能直接分享；仓库标签复制的是仓库本身。键位：上下键移动、Enter 执行、Esc 关掉。

### 查找

`Ctrl+F`（或 `/`）打开查找栏，`Enter` / `Shift+Enter` 在匹配之间跳转，`Esc` 关闭。

匹配用 CSS Custom Highlight API 绘制，而不是往 DOM 里插 `<mark>`——每次增量更新都会重写文本节点，插进去的标记会被下一次更新冲掉。所以每次更新后重新计算区间。

搜的是**整个已渲染文档**，不只是可见部分：在日志里就是已加载的全部行。扫描到 4000 个匹配就停，免得一个单字母的查询把窗口卡死。

### 日志与纯文本

`.log`、`.txt`、`.jsonl` 这些不按 Markdown 渲染：一行就是一行，行号可以点。

错误按三层判断，依次优先。行内**大写**的错误词就算数（`Failed`、`ERROR`）——小写的不算，因为命令行里会出现 `--ignore-shader-error=1` 这种。行首附近的**显式级别词**优先于其余两条，所以一条 `WARN` 里引用了 `permission denied` 仍然是警告。以上都没有时，看**这一行长什么样**：Python 的 `Traceback (most recent call last)`、`ModuleNotFoundError:`、`AssertionError`（含 pytest 的 `E` 标记）、Rust 的 `assertion ... failed`、`command not found`、PowerShell 的 `is not recognized as`、`npm ERR!`、`error TS2304`，以及非零的 `exit status`。

堆栈行是**上一条错误的延续**，不是新的错误：它们跟着上面那条错误染色，也不进大纲，所以 30 行的 traceback 是一个整体，而不是 30 条警报。

超大日志只读**尾部 8MB**，界面上方会说明省略了多少。

### 源码

有时候报告讲得不够，需要直接看代码本身。任何源码文件都能开成标签：

```powershell
mdv src\main.rs
```

- **带行号**：一行一行排，所以 `@src/main.rs:41` 可以粘回提示词，和 diff 的行号是同一种引用；点行号即可复制。
- **语法着色**：和代码块用同一个内嵌高亮器、同一套配色；按 120 行一块、块接近视口时才着色 —— 十万行的生成文件也是秒开，滚到哪儿染到哪儿。
- **实时**：文件被监视，agent 边改你边看，不会跳走阅读位置，和报告一样。
- **从头读**：日志有用的部分在尾部，源码有用的部分在开头，所以超大文件保留开头，并在顶上说明省略了多少。
- **不套日志语义**：代码里出现 `Error` 不会被染成错误行，因为那多半不是错误；级别着色是日志的事。

源码文件也在快速打开（`Ctrl+P`）里，也能拖进窗口；它们有自己独立的扫描配额，所以再大的 `src/` 也挤不掉报告。收件箱仍然只列报告。

暂时没有符号大纲、不能折叠 —— 长文件里找名字用 `Ctrl+F`。能上多少色取决于内嵌的 highlight.js（36 种语法，清单在 `web/vendor/README.md`）；它没有的语言（PowerShell、Dart）照样能开，有行号、只是不上色。

### 外观

![深色主题](docs/screenshot-dark.png)

工具栏的太阳/月亮按钮循环切换 `自动 → 浅色 → 深色`。`自动` 跟随系统，系统主题变了它也实时跟；显式选择优先于它。原生标题栏会一起变，不会出现界面与标题栏割裂的情况。

选择和语言存在同一份配置里，并且启动时就被烘进页面，所以不会先闪一下错误配色。

### 界面语言

工具栏最右边那个按钮显示 `自动 / 中文 / EN`，点一下循环切换。`自动` 跟随系统语言；显式选择优先于它，并且重启后仍然记得。

偏好存在 `%LOCALAPPDATA%\mdv\config.json`；那里不可写时依次退到 exe 同级目录、当前目录。`MDV_LANG=zh` 或 `MDV_LANG=en` 可以覆盖自动检测。

切换只影响界面文字，**不会动文档内容**。

## 读代码改动

![读代码改动：双行号、词级标记、hunk 进大纲](docs/screenshot-diff.png)

```powershell
mdv --diff                  # 相对 HEAD 的全部未提交改动
mdv --diff --staged         # 只看已暂存
mdv --diff --path services  # 只看某个子目录
```

它回答的是"agent 刚才到底改了什么"，而且就在你已经在读的那个窗口里。**只读，不编辑**，所以它不是 IDE diff 的替代品。

它现在开成一个**标签**，和它谈论的那些报告在同一条标签栏里；`mdv --diff report.md` 两个一起给。

给到你的：

- **双行号**（旧/新），这样一句引用不会有歧义
- **词级标记**：只高亮真正变化的词，不是整行
- **语法着色**：常用语言都上色，深浅两套主题
- **hunk 进大纲**，40 个 hunk 的改动也能靠侧栏跳转
- **点行号**复制 `@path:line`，粘回提示词即可；删除行会注明
- **实时**：仓库被监视，agent 边改边看，约 150ms 内更新，且不跳走你的阅读位置
- **未跟踪的新文件也在内**——`git diff` 从不显示它们，而"凭空多了个文件"恰恰最不能漏

明确说清局限：单栏（并排是下个版本）、只读、不能折叠 hunk、只看相对 `HEAD` 的未提交改动。要"这个 PR 改了什么"，用 GitHub 或让 agent 写报告。

### 键位

| 键 | 作用 |
|---|---|
| `j` / `k` | 逐行滚动 |
| `d` / `u` | 半屏 |
| `Space` / `Shift+Space` | 整屏 |
| `g` / `G` | 到顶 / 到底并恢复跟随 |
| `f` | 切换「跟随」 |
| `y` | 复制选区的引用（`@路径:行号` + 引用块） |
| `Ctrl+P` | 快速打开：报告、日志、纯文本、源码（按文件名/路径筛选） |
| `Ctrl+B` | 收起/展开大纲 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+Shift+T` | 恢复最近关闭的标签（最多回退 20 个） |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换标签 |
| `Alt+←` / `Alt+→` | 后退 / 前进：走过的标签，以及从大纲、脚注跳过去的位置 |
| `Ctrl+R` | 强制重载 |

## 结构

```
crates/core/     纯逻辑，无 UI 依赖，91 个单元测试
  block.rs       Markdown → 顶层块（每块独立 HTML + 行号 + 大纲 + 列表项拆分）
  patch.rs       块级 diff + 列表项级二级 diff → 游标式指令
  doc.rs         文件重读 → 变更检测 → 产出 Patch
  quote.rs       选区 → @path:行号 引用块
  watch.rs       notify + 合并窗口（静默 150ms，封顶 400ms）
  plain.rs       日志 / 纯文本行（级别、时间戳、错误进大纲）
  code.rs        源码：带行号的行，加上交给前端着色的语法名
  inbox.rs       目录里的文件清单：收件箱只列 Markdown，快速打开还带上其余可读文件

crates/app/      wry + tao 窗口壳、IPC、标签页管理、单实例转发
  single.rs      已运行时把文件交接给常驻实例，自己退出
  build.rs       调 rc.exe 把 assets/icon.ico 编进 exe 资源
web/             零框架前端：贴 DOM、保持滚动位置、mermaid、键位
  vendor/        mermaid 的 gzip 产物（构建期内联）
assets/          应用图标（make_icon.py 生成，分级画法：小尺寸用简化版）
```

数据流：

```
文件变化 → notify(防抖) → 重解析 → 块哈希 diff → 指令序列
        → WebView2 只替换变化的块（列表只替换变化的 <li>）
        → 把视口顶部的块钉回原位
```

## 约定

工作约定写在 **[AGENTS.md](AGENTS.md)**（[中文](AGENTS.zh-CN.md)），是改这个仓库的准绳：

- **代码注释、提交信息与开发者诊断用英文**；界面文案中英双语；CJK 测试数据刻意保持中文。
- 提交信息遵循 Conventional Commits，一个提交只做一件逻辑上的事。
- 每份面向读者的文档都有中英两份、顶部互相链接；改一侧就在同一个提交里改另一侧。
- 注释不是靠手敲整份文件翻的：`scripts/apply_cmtmap.py` 按精确行映射（`scripts/cmtmap-*.json`）替换，能证明代码本身一字未动。

## 诊断

```powershell
$env:MDV_DEBUG = "1"      # 每次增量更新打印 rev / total / op 类型（INNER = 块内更新）
$env:MDV_PORT_FILE = "C:\tmp\mdv-port.txt"   # 覆盖单实例端口文件位置
```

## 已知限制

- **公式未接入 KaTeX**：`$x$` 目前显示为未渲染的等宽文本（分隔符用 CSS 还原），不会渲染成排版公式。
- **全局热键**（`Ctrl+Alt+R` 唤出）尚未实现，目前靠任务栏 / 单实例转发唤出。
- 历史版本 diff 尚未实现。

## 验收

```powershell
cargo test                                                  # 121 个单元测试（core 91 + app 30）
powershell -ExecutionPolicy Bypass -File scripts\live-test.ps1   # 真实流式渲染验收
```
