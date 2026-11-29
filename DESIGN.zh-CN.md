# mdv — 面向 Agent 工作流的 Markdown 阅读器

<p><a href=DESIGN.md>English</a> · <b>简体中文</b></p>

> 设计文档 v0.1
> 一句话：一个常驻的、键盘优先的、几十 MB 的 Markdown 阅读终端 —— 守护 agent 的输出目录，报告正在写也能稳定地读，读完把「引用 + 意见」一键丢回给 agent。

---

## 0. TL;DR

| | |
|---|---|
| **形态** | 原生桌面窗（Windows 优先），系统 WebView2 负责排版渲染，Rust 承担全部逻辑 |
| **技术** | Tauri 2（壳）/ comrak（AST）/ syntect（代码高亮）/ notify（监听）/ SQLite（状态）；前端**零框架、零 npm、零构建**，只有一个 `index.html` + 一个 `app.js` |
| **杀手特性** | ① 块级增量渲染 + 滚动锚定（边写边读不闪不跳）② 报告收件箱 ③ 选区 → `@path:行号` 引用回注 |
| **预算** | 安装包 < 15MB、冷启 < 300ms、常驻 100–200MB、空闲 CPU 0% |
| **MVP 工期** | 核心 3–4 天（业余节奏），出可用品 ~1 个周末 |

**目标不是"做个小 VSCode"，而是：比 VS Code 的 Markdown 预览更好读，比它轻一个数量级。**
「好用」保留，「重」丢掉。

---

## 1. 「太重」要翻译成硬约束

「重」不是一个形容词，它可以被量化成五条工程约束。这张表是后面所有选型决策的依据：

| # | 维度 | VS Code 现状（典型） | 本项目的预算 | 为什么这条对你重要 |
|---|---|---|---|---|
| C1 | 冷启动 | 1.5–3s（带插件更多） | **< 300ms 出画面** | agent 刚跑完，你要立刻看结论，不想先等 IDE 醒 |
| C2 | 常驻内存 | 400MB–1GB，约 10 个进程 | **100–200MB，3 个进程内** | 你要一直挂着它接新报告 |
| C3 | 磁盘 | 400MB+，且随扩展膨胀 | **< 15MB，无扩展机制** | 它应该像一个 `less`，不是一个平台 |
| C4 | 心智负担 | 编辑器/工作区/扩展/设置/快捷键体系 | **只有"读"这一件事** | 你不再改代码，IDE 的 90% 界面是干扰 |
| C5 | 自动化接口 | CLI 打开文件要等窗口，扩展 API 是 JS | **`mdv x.md` 转发给常驻实例，<100ms 换内容** | agent 可以在结尾直接写 `mdv report.md` |

一个必须提前说清的诚实结论：**C2 的收益是 3–6 倍，不是 10 倍**。因为只要用系统 WebView2 排版，就一定有一个 webview 进程（约 80–150MB，含 mermaid 时更高）。真正 10 倍以上的降维只出现在"纯原生绘制"（egui，30–70MB），代价是渲染质量 —— 见 §4.3。**启动、体积、心智负担**这三项才是数量级的改善，而它们恰好是你抱怨的那部分。

---

## 2. 你和 VSCode 的工作流差异（为什么现成方案都不够）

VS Code 的 Markdown 预览有个隐藏假设：**你在写，预览是编辑的副产品**。于是它天然缺少三件事。你的实际工作流恰好全部命中：

| # | VS Code 的假设 | 你的实际情况 | 后果 |
|---|---|---|---|
| 1 | 文件是静止的，你按需刷新 | agent **正在写**这个文件，你已经在看了 | 需要手动刷新、页面跳动、半成品闪烁 |
| 2 | 文档是"我打开的那个" | 一天产出十几份报告，散在 `reports/` | 需要「收件箱」，而不是"文件→打开"对话框 |
| 3 | 读完就结束了 | 读完要**回话**：追问、纠错、让它继续 | 需要把选中段落变成可粘贴的引用 |

现成方案逐个排除：

| 方案 | 为什么不够 |
|---|---|
| VS Code + 预览 | 为了读 2000 字，启动一个 1GB 的编辑器 |
| Typora / Obsidian | 编辑器/知识库导向，付费或重；没有目录守护与流式跟随 |
| 浏览器 + Markdown 插件 | 要刷新，无目录概念，无本地文件权限 |
| `glow` / `mdcat` (TUI) | 极轻、极快，但 mermaid、数学公式、宽表格一律投降 |
| 通用 md 阅读器 | 都假设"静态文件 + 单文件 + 手动打开"，没人优化"文件正在增长" |

**差异化只有一处：它知道这些文档是 agent 写的、是活的、是会变的、需要回话的。** 其余功能做到"不比 VSCode 差"即可。

---

## 3. 需求清单

### P0 — 没有它就不成立

| 编号 | 需求 | 验收标准 |
|---|---|---|
| R1 | **秒开与常驻** | 单实例常驻；`mdv path` 转发给已运行实例；全局热键 `Ctrl+Alt+R` 唤出，响应 < 100ms |
| R2 | **报告收件箱** | 配置若干 root 目录，递归监听；新 `.md` 自动入列并标未读；列表显示 H1 标题、大小、时间 |
| R3 | **流式稳定渲染** | agent 追加写入时，块级增量更新；滚动位置不跳、不闪；用户向上滚动即"暂停跟随"，显示"↓ N 条更新" |
| R4 | **高质量渲染** | GFM 全量（表格/任务列表/脚注/自动链接）；代码高亮 + 复制按钮；mermaid 图；KaTeX 公式；失败一律降级为源码块而非白屏 |
| R5 | **键盘导航** | 大纲侧栏、文档内搜索、`j/k` `d/u` `g/G`、`[`/`]` 上下篇、`f` 切换跟随、`y` 复制引用 |
| R6 | **引用回注** | 选中文本 → 生成 `@reports/x.md:142-158` + 引用块 → 剪贴板，可直接粘回 agent |
| R7 | **阅读位置记忆** | 重开文档回到上次位置（按内容锚定，不是按像素） |

### P1 — 让每天用着舒服

- 变动历史快照 + 「agent 改了什么」diff 视图
- 文档内标题跳转（锚点）、脚注回跳
- 主题：浅/深/护眼（暖色）；字号缩放 `Ctrl +/-`
- 导出 PDF / 复制整篇为纯文本
- 全局热键打开后的"最近 5 篇"命令面板

### P2 — 锦上添花

- 跨报告全文搜索（tantivy）
- 段落批注，批量导出为一份"审阅意见.md"
- 自定义 CSS、自定义键位
- 双栏对照（新旧版本）

### 非目标（明确不做，防止它变重）

✗ 编辑 Markdown　✗ 笔记库/双链　✗ 云同步　✗ 插件系统　✗ 多标签页超过 10 个　✗ 移动端

---

## 4. 技术选型

### 4.1 四个候选

| 方案 | 冷启 | 常驻 RSS | 产物 | 渲染力 | 开发量 | 结论 |
|---|---|---|---|---|---|---|
| **A. Tauri 2 + WebView2** | 150–300ms | 100–200MB | 8–15MB | ★★★★★ | 低 | **推荐** |
| B. `wry` 裸 webview | 130–280ms | 90–180MB | 6–10MB | ★★★★★ | 中 | 备选（想纯 cargo 构建时） |
| C. 纯原生 `egui` | 60–120ms | 30–70MB | 5–10MB | ★★☆ | 高 | 不推荐（见 4.3） |
| D. `ratatui` TUI | 15ms | 5MB | 3MB | ★☆ | 中 | 只在"全终端工作"时选 |

### 4.2 推荐：A = Tauri 2，但前端刻意保持"原始"

关键设计决定：**不让 React/Vite/TypeScript 生态进来**。前端就是 `web/index.html` + `web/app.js` + `web/style.css` 三个静态文件，`frontendDist` 直接指向目录，`beforeDevCommand` 留空。理由：

1. **Rust 侧生成 HTML**：Markdown → AST → 逐块 HTML 全部在 Rust 里完成，前端只做「把 HTML 字符串贴进 DOM」和「键位处理」。
2. **代码高亮在 Rust 里做**（syntect），不引 Shiki/highlight.js —— 省掉几百 KB 与一次 JS 解析。
3. **只有 mermaid 和 KaTeX 必须是 JS**，两者都用 `<script defer>` + 按需加载（文档里出现该语法才加载 2.8MB 的 mermaid）。
4. 构建链只剩 `cargo` + `tauri-cli` 两样东西，没有 `node_modules`。**心理上的"轻"和物理上的"轻"同样重要。**

Tauri 相比裸 `wry` 换来的东西（都是 Rust 侧、都是几行配置）：单实例转发、全局热键、托盘、系统通知、`PrintToPdf`、安装包生成。这些自己接要多花 1–2 天，且 `wry` 的 IPC 要手写。

### 4.3 为什么不用纯 egui（这是唯一需要认真反驳的选项）

它确实最轻（30–70MB、5MB 二进制）。但排除它的理由是**你读的是中文技术报告**：

- `egui` 没有真正的富文本排版：中文断行、中英混排间距、两端对齐都会露怯；长文阅读疲劳度明显更高。
- `egui_commonmark` 对**表格**（无自动列宽、无横向滚动、无 sticky 表头）和**嵌套列表**支持薄弱。
- **mermaid 无解**（需要 JS 引擎）；**KaTeX 无解**（要么像素级重画公式，要么嵌 WebView —— 那就等于方案 A 但架构更丑）。
- 文本选择、复制富文本、Ctrl+F 查找、滚动惯性与动力学，全部要自己实现。

结论：**你的核心诉求是"读得舒服"，那就把排版交给专业的排版引擎（WebView2/Blink）。** 用 Rust 换掉的是"逻辑层"（文件监听、增量解析、索引、状态机），而不是"渲染层"。这恰好也是 Rust 最擅长的位置。

> 什么时候该反过来选 C/D：如果报告里永远没有图表和公式、且你 90% 时间在终端里 —— 那么 `glow` 已经够用了，本项目也就不必写。

### 4.4 渲染内核：comrak 而非直接 `markdown_to_html`

必须**解析成 AST 再自己逐块渲染**，而不是调 `comrak::markdown_to_html` 一步到位。三个原因：

1. 需要 **`sourcepos`**（每个节点的起止行号）→ 才能生成 `@path:142-158` 引用。
2. 需要**块级 diff** → 才能只替换变化的 DOM 节点。
3. 需要按块类型**特殊渲染**（mermaid、代码高亮、表格包滚动容器）。

`comrak` 优势：GFM 全兼容、`AstNode.sourcepos` 原生可用、AST 可遍历。备选 `pulldown-cmark`（更快、offset 迭代器好用，但 GFM 扩展略少）。注意 comrak 各版本 API 有变动，以 docs.rs 为准。

---

## 5. 架构

```
┌───────────────────────────── Tauri 进程（单实例）──────────────────────────────┐
│                                                                              │
│  CLI / 热键 / 托盘入口                                                          │
│        │  (clap 解析 → 若已有实例，命名互斥体检出后转发路径并唤出窗口)                 │
│        ▼                                                                      │
│  ┌────────────────────── crates/core（纯逻辑，可单测，无 UI 依赖）──────────────┐  │
│  │  watch.rs    notify + 分级防抖(150ms)，处理 rename/原子替换/截断             │  │
│  │  doc.rs      文档状态机：全文解析 → 顶层块切分 → 变化检测 → 产出 Patch       │  │
│  │  render.rs   块 → HTML（syntect 高亮、mermaid 占位、表格容器、行号标注）      │  │
│  │  patch.rs    块 LCS diff → JSON 指令序列                                    │  │
│  │  inbox.rs    root 递归扫描 + 新文件入列 + 未读                               │  │
│  │  store.rs    SQLite：阅读位置/未读/历史快照                                   │  │
│  │  quote.rs    选区行号 → @path:行 引用块                                      │  │
│  └─────────────────────────────┬───────────────────────────────────────────┘  │
│                                │ Tauri command / event(JSON)                   │
│  ┌─────────────────────────────▼───────────────────────────────────────────┐  │
│  │  WebView2 窗口：web/index.html + app.js + style.css（零框架）               │  │
│  │    · 应用 patch 指令（最小 DOM 变更）                                       │  │
│  │    · 滚动锚定：变更前后保持视口顶部块不动                                     │  │
│  │    · 跟随模式判定（距底 < 120px 才跟随）                                     │  │
│  │    · 键盘事件 → invoke；mermaid/KaTeX 按需渲染                               │  │
│  └────────────────────────────────────────────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────────────┘
```

**渲染与逻辑的边界**：Rust 只吐「HTML 字符串 + 块元数据」，绝不管像素。JS 只管「贴 DOM + 滚动 + 键位」，绝不管 Markdown 语义。这条边界守住了，两边都能单测。

---

## 6. 关键机制

这一节是整个设计的重心。R1/R2 是普通工程，**R3（流式稳定渲染）才是这个软件的技术含量所在**。

### 6.1 变更检测：全文重解析 + 块级复用

先否掉一个诱人的方案——「只读新增字节、增量解析 Markdown」：Markdown 的块边界依赖上下文（列表可以无限嵌套、代码围栏要配对、表格要表头），增量解析的正确性成本远高于收益。

实际方案：**全文解析（便宜）+ 块级哈希复用（省的是渲染和 DOM）**。

```rust
// crates/core/src/doc.rs
pub struct Doc {
    path: PathBuf,
    rev: u64,
    blocks: Vec<Block>,   // 已渲染块
}

#[derive(Clone)]
pub struct Block {
    pub id: u32,          // 文档内稳定序号
    pub hash: u64,        // 块源码的 xxh3
    pub kind: Kind,       // Heading / Code / Mermaid / Table / Quote / …
    pub line_start: u32,  // 1-based，来自 comrak sourcepos
    pub line_end: u32,
    pub html: String,
}

pub fn poll(&mut self, src: &str) -> Option<Patch> {
    let blocks = render::split_blocks(src)?;      // comrak 解析 + 顶层子节点切分
    if blocks == self.blocks { return None; }     // 内容没变，直接返回（防抖后常见）
    let ops = patch::diff(&self.blocks, &blocks); // 按 hash 做 LCS
    self.blocks = blocks;
    self.rev += 1;
    Some(Patch { rev: self.rev, ops, /* + 草稿块 */ })
}
```

性能实测预期：1MB 的 Markdown，comrak 解析 + 切块约 **5–15ms**。配上 150ms 防抖，agent 每写一小段触发一次，CPU 占用可以忽略。真正贵的是 syntect 高亮和 mermaid 渲染，而它们被哈希缓存挡住了（未变的块不重渲染）。

**草稿块（draft）**：如果文件末尾是不完整的块（未闭合代码围栏、写到一半的段落），单独作为 `draft` 输出，渲染成半透明 + 尾部光标样式。**并且草稿块绝不触发 mermaid 渲染** —— 避免每 150ms 重画一次图表。

### 6.2 Patch 协议：让前端做最小 DOM 变更

不要 `innerHTML = 整篇`。那会：丢滚动位置、丢选区、闪一次、mermaid 全部重渲染。

```json
{
  "doc": "reports/audit.md",
  "rev": 17,
  "ops": [
    { "op": "update", "index": 4, "id": "b4", "html": "<pre>…</pre>" },
    { "op": "insert", "index": 9, "id": "b9", "html": "<p>…</p>" },
    { "op": "remove", "from": 12, "count": 1 },
    { "op": "draft",  "html": "<p>正在输出…</p>" }
  ]
}
```

前端按 `data-block-id` 定位现有节点，只替换被点名的块。**块数量级在几百到几千，LCS 完全够用**（`similar` crate）。

### 6.3 滚动锚定：这是"不跳"的关键

用户在读第 300 行，第 5 行被 agent 改掉了 —— 如果只是 patch DOM，浏览器会把视口整体上移/下移若干像素，阅读瞬间中断。

```js
// web/app.js
function applyPatch(patch) {
  const anchor = currentAnchor();          // 视口顶部第一个可见块
  const offset = anchor ? window.scrollY - anchor.top : 0;

  for (const op of patch.ops) applyOp(op);

  if (following) { scrollToBottom(); return; }   // 跟随模式：主动跟随
  if (anchor) {
    const el = document.querySelector(`[data-block-id="${anchor.id}"]`);
    if (el) window.scrollTo({ top: el.getBoundingClientRect().top + window.scrollY - offset, behavior: 'instant' });
  }
}
```

两个细节决定成败：
- **锚点用块，不用像素**。块被整个删除时，退化为「锚点之后的第一个存活的块」。
- **`behavior: 'instant'`**，不要 `smooth` —— 平滑滚动在流式更新里会看起来像抽筋。

### 6.4 跟随模式：`tail -f` 的语义

```js
const FOLLOW_THRESHOLD = 120; // px
following = isNearBottom() || !userHasScrolledSinceLastOpen;
```

| 用户动作 | 行为 |
|---|---|
| 文档底部可见（距底 < 120px） | 自动跟随，新内容滚入视口 |
| 用户向上滚动 > 120px | 退出跟随，右上角出现「↓ 3 条更新」，不打扰 |
| 点击提示 / 按 `f` / 滚回底部 | 恢复跟随并立即滚到底 |
| 切换文档 / 重新打开 | 恢复上次位置，**不**自动跟随（阅读历史 ≠ 实时日志） |

这条规则是整个软件手感的来源：**agent 在写时它是 `tail -f`，你开始读时它是静态文档，两者之间无感切换。**

### 6.5 阅读位置：按内容锚定，不按像素

agent 每改一次，行号就全变了，存 `scrollTop` 毫无意义。

```sql
CREATE TABLE positions (
  path      TEXT PRIMARY KEY,
  block_id  INTEGER,   -- 上次所在块
  block_hash INTEGER,  -- 该块内容哈希
  ratio     REAL,      -- 块内相对偏移 0..1
  updated_at INTEGER
);
```

恢复顺序：`block_hash` 精确命中 → 命中则按 `ratio` 定位；未命中 → 找**最接近的标题块**（内容大改时至少落在同一章节）；再不行 → 顶部。

### 6.6 引用回注：把"读"和"回话"连起来

这是让这个软件真正融入 agent 工作流的一环，实现却极简：

```rust
// crates/core/src/quote.rs
pub fn quote(path: &str, block: &Block, selected: &str) -> String {
    let mut s = format!("@{path}:{}-{}\n", block.line_start, block.line_end);
    for line in selected.lines() {
        s.push_str("> "); s.push_str(line); s.push('\n');
    }
    s
}
```

粘回给 agent 的效果：

```
@reports/2026-02-03-audit.md:142-158
> 这里的重试逻辑在 5xx 时会无限放大请求量,
> 建议加指数退避并设上限。
```

agent 能精确定位到那份报告的那么几行，不需要你再复述上下文。**这一条决定了软件是"一个好用的 md 阅读器"还是"agent 工作流的一部分"。**

### 6.7 收件箱

```toml
# 配置：~/.config/mdv/config.toml
[[roots]]
path = "~/reports"          # 全局报告目录
[[roots]]
path = "./reports"          # 当前项目
[[roots]]
path = "./.agent/reports"
```

- 递归监听，只认 `.md`/`.markdown`；忽略 `.git`、`node_modules`、隐藏目录。
- **永不读取整个文件来取标题**：只读前 4KB，正则抓第一个 `^# +(.+)$`，失败则用文件名。
- 列表排序按 `mtime` 倒序；新文件（watch 的 `Create` 事件）标记未读并触发系统通知（可关）。
- 单文件写入频繁时，列表只在**首次出现**和**停止变化 2s 后**更新标题，避免列表抖动。

### 6.8 性能预算与降级

| 场景 | 预算 | 手段 |
|---|---|---|
| 首屏（1MB 文档） | < 150ms | 先渲染前 200 块，再渐进来剩下的 |
| 超大文档（> 5000 块） | 可滚动 | `content-visibility: auto` + `contain-intrinsic-size` —— 一行 CSS 换到浏览器自带的虚拟化，无需手写虚拟列表 |
| 单次 patch | < 50ms | 块级复用 + 高亮缓存 |
| 空闲 | 0% CPU | 防抖后无变化即不进渲染路径 |
| 内存 | < 200MB | 不缓存全文 HTML；mermaid 只在定稿块渲染 |

### 6.9 源码：不是日志

源码本来可以走日志渲染器 —— 两者都是「块里的行」，绝大多数行看起来也对。但例外恰恰是最要紧的那几行：含 `ERROR` 或 `Failed` 的代码行会被染成错误，以 `at ` 开头的缩进行会被当成堆栈帧。所以源码有自己的渲染器（`mdv-core::code`）：同样的行网格，去掉全部日志判断，另外在块上带上语法名。

三个值得保留的后果：

1. **读头不读尾。** 日志有用的部分在尾部，源码有用的部分在开头。超大的源码保留前 4MB 并说明省略了多少 —— 和日志的 8MB 尾部是相反的取舍。
2. **按块着色、接近才染。** 高亮来自内嵌的 highlight.js，它一次处理整段字符串、不按行。于是每 120 行一块整块着色，再按行拆回标记（换行处被切断的 span 重新打开），多行注释和 docstring 才不会掉色；这项工作只在块接近视口时做，所以十万行的生成文件和一百行的文件开得一样快。
3. **没有大纲。** hunk（diff）和错误行（日志）是渲染器本来就知道的东西；函数边界不是，除非给每种语言写一个真解析器。空栏比错误的大纲诚实，所以源码标签下大纲栏是隐藏的。

---

## 7. 目录结构与依赖

```
viewer/
├─ Cargo.toml                  # workspace
├─ crates/
│  ├─ core/                    # 纯逻辑，无 Tauri 依赖 → 可 cargo test 快跑
│  │  ├─ src/{doc,block,render,patch,watch,inbox,store,quote}.rs
│  │  └─ tests/fixtures/*.md   # 快照测试
│  └─ app/
│     ├─ src/main.rs           # Tauri 入口、命令、热键、托盘、单实例
│     ├─ tauri.conf.json
│     └─ icons/
├─ web/                        # 零构建静态前端
│  ├─ index.html
│  ├─ app.js                   # patch 应用 / 锚定 / 跟随 / 键位
│  ├─ style.css                # 排版是本项目的半个产品，见 §7.2
│  └─ vendor/{mermaid.min.js, katex/}
└─ DESIGN.md
```

### 7.1 依赖清单

| 用途 | crate | 备注 |
|---|---|---|
| 窗口/壳/打包 | `tauri` 2.x | 备选裸 `wry` |
| 单实例转发 | `tauri-plugin-single-instance` | 或 Windows 命名互斥体 |
| 全局热键 | `tauri-plugin-global-shortcut` | `Ctrl+Alt+R` |
| 托盘/通知/PDF | `tauri-plugin-*` | 按需，别一次全上 |
| 文件监听 | `notify` + `notify-debouncer-full` | 防抖是第一道性能闸 |
| Markdown | `comrak` | 要 `sourcepos` |
| 代码高亮 | `syntect` + `two-face` | 主题与 VSCode 视觉对齐 |
| 块 diff | `similar` | 行级/块级 LCS |
| 文本 diff（P1） | `imara-diff` | 历史版本对比 |
| 状态存储 | `rusqlite`（bundled） | 单文件 DB，无服务 |
| 哈希 | `xxhash-rust` | 块哈希，快 |
| CLI | `clap` | 子命令很少，保持精简 |
| 剪贴板 | `arboard` | 引用回注 |
| 日志 | `tracing` + `tracing-appender` | 出问题能查 |
| 错误 | `anyhow` / `thiserror` | core 用 thiserror，app 用 anyhow |

### 7.2 排版规范（半个产品）

你这台机器上可用的字体已经确认：`等线 Deng`、`SimSun`、`Cascadia Code/Mono`、`Consolas`。

```css
:root {
  --font-text: "Microsoft YaHei UI", "Segoe UI", "Deng", system-ui, sans-serif;
  --font-mono: "Cascadia Code", "Cascadia Mono", Consolas, monospace;
  --measure: 72ch;      /* 中文约 40 字/行，长文最舒适的区间 */
  --lh: 1.75;
  --fs: 16.5px;
}
.prose { max-width: var(--measure); margin-inline: auto; }
```

- **不要 `text-align: justify`**：中英混排时会产生随机的大空洞，比左对齐难读得多。
- 代码块：`overflow-x: auto` + 右上角复制按钮 + 语言角标；**永远不要自动折行**（报告里折行的命令会让人误读）。
- 表格：外层 `overflow-x: auto`，`thead` sticky；表格在窄窗里横向滚动而不是压扁。
- mermaid：`max-width: 100%`，失败时渲染为一个带"图渲染失败"提示的源码块，绝不留白。
- 块级标题加 `scroll-margin-top`，让锚点跳转不被顶栏挡住。
- 主题变量集中，护眼主题只是换 6 个颜色值。

---

## 8. 里程碑

| 阶段 | 内容 | 验收 | 估时 |
|---|---|---|---|
| **M0** 骨架 | Tauri 窗口 + `mdv x.md` + comrak 渲染 + 静态 CSS | `mdv x.md` < 300ms 出画面，排版可读 | 0.5d |
| **M1** 流式 | watch + 全文解析 + 块 diff + patch + 滚动锚定 + 跟随 | 用脚本逐行追加 200 行，画面**不闪不跳**、跟随正确 | 1d |
| **M2** 收件箱 | roots 监听 + 侧栏列表 + 未读 + 位置记忆 + 单实例/热键 | 新报告自动出现，切换文档回到原位置 | 1d |
| **M3** 渲染增强 | syntect 高亮、表格/任务列表/脚注、mermaid 懒加载、KaTeX、大纲 | 拿一份真实 agent 报告对比 VS Code 预览，明显更好读 | 1d |
| **M4** 回注 | 选区提取 + 行号 + 引用块 + 剪贴板 + 完整键位 | 复制粘贴回 agent，能精确定位 | 0.5d |
| **M5** 可选 | 历史快照 + diff、PDF 导出、全文搜索 | — | 1–2d |

**M0+M1 是全部价值所在**（约 1.5 天）。如果只做两天，就做 M0+M1+M4：能实时读、能回话，收件箱用手工路径凑合。

M1 的自测脚本（务必先写这个，它就是 R3 的验收机）：

```bash
for i in $(seq 1 200); do
  echo "- 第 $i 条：这是一行用来测试增量渲染稳定性的文字" >> /tmp/stream.md
  sleep 0.05
done
```

> 预期：文字像终端输出一样稳定流入，滚动条不抖，已读部分纹丝不动。

---

## 9. 已知的坑（按踩中概率排序）

1. **UTF-8 边界截断**：按字节增量读取时，多字节汉字会被劈开。要么回退到最近的字符边界重读，要么干脆全文读（推荐，1MB 只要几毫秒，不值得为此优化）。
2. **Windows 文件事件不干净**：agent 若用「写临时文件 + rename」的原子替换，你会收到 `Remove` + `Create` 而非 `Modify`。必须比对文件 ID / 大小 / mtime，否则会误判"文档被清空"而重排页面。
3. **冷启动里最慢的是 WebView2 初始化**（约 100–200ms，首次更久）。对策：常驻实例 + 窗口预先创建为隐藏，热键只做 `show()`，把 C1 从 300ms 压到 <50ms。
4. **mermaid 是最贵的单点**：绝不在草稿块和未变块上调用 `mermaid.run()`；图表块加 `data-mermaid-src` 缓存，源码不变则不重画。
5. **中文断行**：`word-break: break-word` 会让长英文串正常换行，但对中文标点仍需 `line-break: strict`（否则句号会跑到行首）。
6. **块 id 的稳定性**：id 若按"序号"分配，插入一块会引爆所有后续 id。用「块序号 + 哈希前缀」组合，或让前端以 `data-block-id` 之外的 `data-key` 做锚定。
7. **Tauri 2 与各插件版本必须对齐同一 MSRV**，先把 `cargo build` 跑通再写业务代码，别一边写一边猜。
8. **`frontendDist` 指向静态目录时，`beforeDevCommand` 必须留空**，否则 dev 模式会等一个不存在的 dev server 而卡住。
9. **`/` 搜索不要自己实现**：直接用 WebView2 的原生 `Ctrl+F`（`webview` 有 find API），或退化为 `window.find()` —— 自研高亮+跳转是纯粹的坑。
10. **Windows 无边框窗口**：先别做自绘标题栏，系统标题栏省 2 天阴影/拖拽/贴边逻辑。`F11` 全屏够了。

---

## 10. 这套设计的取舍一览

| 我放弃了 | 换来了 |
|---|---|
| 纯 Rust 渲染（egui） | 中文排版、mermaid、公式、文本选择 —— 全部白送 |
| 前端框架（React/Svelte） | `node_modules` 消失，构建链只剩 `cargo`，冷启更快 |
| 增量 Markdown 解析 | 实现简单 10 倍，正确性有保证，性能损失可忽略（全文解析 <15ms） |
| 编辑能力 | 产品边界清晰，界面只剩"文档"和"列表" |
| 1–2 天的自研基础设施 | 用 Tauri 插件换单实例/热键/托盘/打包 |

**一句话总结取舍：渲染交给 Chromium，逻辑交给 Rust，复杂度留给命令行。**

---

## 11. 实现后记：真跑起来之后，设计改了哪些

上面是动手前的设计。真正把它跑起来、用真实流式写入压测之后，有几处判断是错的。记在这里比改掉前面的正文更有价值。

### 11.1 选型从 Tauri 改成了 wry + tao

原方案选 Tauri 2，实际改成了裸 `wry` + `tao`。理由不是 Tauri 不好，而是这台机器上 **github.com 不可达**（`curl` 直接超时），而 Tauri 的打包链路和一部分插件需要它；加上 Tauri CLI 本身是个大型 bin crate，跟「构建链只有 cargo」的目标相悖。

`wry` 少了什么：单实例转发、全局热键、托盘、安装包生成，都得自己接。这些目前都没做，也都不影响「读报告」这个主流程。

**结论：方案 A 换成方案 B，其余架构不变。**

### 11.2 块哈希不能包含行号（单测当场抓到）

第一版把 `data-lines="142-158"` 渲染进块的 HTML 再算哈希。测试 `delete_block` 立刻失败：

```
left:  [... data-lines="5-5" ...]   // 实际
right: [... data-lines="3-3" ...]   // 期望
```

删掉文档中间一段，后面**所有**块的行号都会变 → 哈希全变 → 整篇重渲染。块级 diff 的价值直接归零，滚动锚定也因为锚点块自身被替换而失效。

**修正**：哈希只算内容，行号完全不进 HTML。引用需要行号时，前端只报「第几块」，由 Rust 用当前文档状态查——顺带解决了「行号可能过期」的问题。

现在有专门的回归测试：`deleting_a_block_above_does_not_touch_blocks_below`。

### 11.3 防抖必须封顶，否则「实时」是假的

设计写「150ms 防抖」，实现成了「等到 150ms 静默」。真实测试打脸：agent 每 60ms 写一次，**永远不会静默**，于是 40 次追加只触发了 2 次渲染——界面在整个写入期间都是冻住的，正是最该动的时候。

**修正**：合并窗口封顶 400ms。静默 150ms 就收手，但持续写入时也每 400ms 强制刷一次。

### 11.4 跟随模式不能被「浏览器的滚动补偿」关掉

原逻辑：滚离底部就退出跟随。实际跑起来画面会莫名停在顶部——浏览器为维持阅读位置做的滚动补偿产生的 `scroll` 事件，被误判成「用户在往上翻」。

**修正**：只有用户真实输入（滚轮/键盘/拖滚动条）后 600ms 内的滚动，才允许退出跟随。

### 11.5 打开文档不该滚到底

一开始对「跟随」过于热情，`open()` 无条件滚到底——读一份已经写完的报告会一打开就停在结尾。

**修正**：末尾没有换行（说明 agent 还在写）才跟随到底，否则从头开始。

### 11.6 大纲高亮的基准点

用「视口第 4 像素」判断当前可见块，但内容区上方还有面包屑，导致高亮比实际章节晚一到两节。改成直接比较**标题块自身的位置**与内容区可视顶，不再经过「可见块下标」这层间接。

### 11.7 WebView2 会吞掉 Ctrl+P

`Ctrl+P` 到不了页面——被 WebView2 当成浏览器打印处理了。`wry` 的 Windows 扩展 trait 上有 `with_browser_accelerator_keys(false)`，关掉后按键直达页面。我们要的是应用，不是浏览器。

### 11.8 中文输入法会污染筛选

在快速打开里输入中文时，拼音组合阶段的每个字母都会触发一次筛选。加 `compositionstart/compositionend` 处理，上屏后再筛。

### 11.9 松散列表曾是一个块（已修）

`- a` 空行 `- b` 这种带空行的列表（agent 最爱这么写）会被解析成**一个** `<ul>`，流式追加条目时整块替换。视觉上无感，但「正选中列表文字 + agent 同时在追加」会丢选区。

**已修**：给列表块加了第二级 diff。列表 HTML 按顶层 `<li>` 拆成「前缀 + 若干项 + 后缀」，块哈希不同但两边都是同构列表时，diff 退化成块内指令（`keep/del/ins`），只动变化的那几项。

- 深度扫描切分，嵌套列表不会被误切；`join()` 保证逐字节还原（有测试守着）
- 结构变化（`<ul>` 变 `<ol>`、start 变了）自动回退为整块替换
- 实测：24 次追加的指令从 `[keep del ins]` 全部变成 `[keep INNER]`

### 11.10 数字上的诚实（实测）

| 主张 | 实测 | 结论 |
|---|---|---|
| 冷启动 | 进程启动 → 窗口出现 **306 ms** | ✅ 达标（目标 < 300ms，边界上） |
| 二进制体积 | release **1.32 MB**；加 mermaid 后 **2.96 MB**；加 CLI 后 **3.2 MB** | ✅ 远优于 15MB 预算 |
| 二次启动转发 | **61 ms**，进程数始终为 1 | ✅ |
| 常驻内存 | 私有内存 **233 MB**（主体 37 + WebView2 196） | ❌ **设计里写的 100–200MB 是错的** |
| 增量渲染不闪不跳 | `scripts/live-test.ps1` 逐行追加 40 行通过 | ✅ |
| 比 VS Code「轻」 | 内存约轻 2–4 倍 | ⚠️ 不是数量级，需修正说法 |

内存这一项必须说准：

- 工作集求和约 445MB 偏大——6 个 WebView2 进程各自重复计算共享的 Chromium DLL 页面。
- 私有内存 233MB 更接近真实代价：renderer 84MB、GPU/浏览器进程 65MB，加若干 utility。
- 对比 VS Code（带几个扩展通常 600MB–1GB 工作集）：**数量级优势只存在于启动（秒 → 毫秒）、磁盘（400MB → 3MB）、注意力（IDE → 一台阅读器）这三项；内存是 2–4 倍，不是 10 倍。**

如果哪天内存变成第一优先级，唯一有效的办法是换纯原生绘制（§4.3 的 egui 方案，30–70MB），代价是 mermaid、公式、中文排版全部重做。以现在的使用场景这个交换不划算——但结论应该由数字说话，不该由设计文档的乐观预估说话。

### 11.11 5.49MB 的前端库怎么塞进 2.96MB 的二进制

mermaid 的 UMD bundle 有 5.49MB。直接 `include_str!` 会让二进制变成 6.8MB，还会拖慢每次启动（页面解析这 5.5MB 脚本）。

**做法**：gzip 内嵌（5.49 → 1.59MB）+ **首次真正需要时才注入**。

- 前端发现 `.mermaid` 块且 `window.mermaid` 不存在 → 发 `need-mermaid`
- Rust 侧 `OnceLock` 解压一次，`evaluate_script` 注入，再回调 `mermaidLoaded()`
- 只给视口附近的图渲染（IntersectionObserver + 800px 预取）——因为 `content-visibility: auto` 下远处的块没有布局，mermaid 量不出尺寸，会画出零宽的图

代价是第一次遇到图表时有一次性注入延迟（约百毫秒级）；换来的是不需要图表的报告完全没有这项开销。

顺带一个细节：mermaid 语法错误时**不抛异常**，而是画一张自己的报错图（"Syntax error in text"）。对阅读者来说源码比那张图有用，所以渲染后要检查 `[aria-roledescription="error"]`，命中就换回源码块。

### 11.12 单实例：一个端口文件，三级候选

`mdv report.md` 第二次执行时不应该再开一个窗口，而应该把文件塞进常驻的那个。实现只用标准库：第一个实例监听 `127.0.0.1` 随机端口，把端口号写进文件；后来的实例读取、连接、发送路径、退出。

坑在于**端口文件写哪儿**：最自然的选择是系统临时目录，但受限账户、沙箱、CI 环境里它不一定可写。而在这种环境下，功能会**静默失效**（后来的实例找不到前一个，于是又开一个窗口）——这种失败最难查。

**做法**：三级候选，从临时目录退到 `LOCALAPPDATA`，再退到当前目录；客户端按同样顺序逐个尝试。另外加了一个握手（`mdv-v1` / `mdv-ok`），避免把路径发给碰巧占用了那个端口的别的程序；陈掉的端口文件则自动降级为主实例。

教训：**凡是"写入某个约定位置"来做进程间约定的设计，都要想清楚那个位置写不进去时怎么办**，否则会得到一个偶尔双开、说不清为什么的工具。

### 11.13 另一条工程教训（编码）

本次开发中我用 PowerShell 批量改写 Markdown，把两个文档的中文写坏了：PS 5.1 的 `Get-Content -Raw` 对无 BOM 的 UTF-8 文件按 GBK 解码，再用 `Set-Content -Encoding UTF8` 写回，就成了二次损坏（已从 git 恢复）。

**Windows 上批量改 UTF-8 文本，别走 PowerShell 的读写管道**——要么用能显式指定编码的 API，要么干脆用编辑器。同理，无 BOM 的 `.ps1` 在 5.1 里会被按 ANSI 读取，含中文的脚本必须带 BOM。
