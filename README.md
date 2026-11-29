# mdv

一个用 Rust 写的 Markdown 报告阅读器，专为「代码不再是手写的，但报告要自己读」这个新工作方式做的。

不再开 VS Code，但每天要读几十份 agent 产出的 Markdown —— mdv 就是那台阅读终端。

![多标签 + 大纲导航](.shots/B1-tabs.png)

## 它解决什么

| 你的痛点 | mdv 的做法 |
|---|---|
| 为读 2000 字启动一个 1GB 的编辑器 | 独立小窗口，冷启动毫秒级 |
| agent 正在写，页面要么不刷新要么乱跳 | **块级增量渲染 + 滚动锚定**，边写边读不闪不跳 |
| 读到一半被自动刷新拽走 | 距底才跟随；你一往上滚就停，只提示「↓ N 条更新」 |
| 一份报告几千行找不到位置 | 左侧**大纲**随滚动高亮，点击跳转 |
| 几份报告来回对照 | **多标签**，各自记住阅读位置 |
| 读完要回话，却要手打上下文 | 选中按 `y` → `@路径:行号` + 引用块进剪贴板 |

## 构建与运行

```powershell
cargo build --release
.\target\release\mdv.exe 报告.md
```

需要 Rust stable + MSVC 工具链；运行依赖系统自带的 WebView2（Win10/11 默认已有）。

**没有 npm，没有 node_modules，没有前端构建步骤。** 前端是三个静态文件（`web/index.html`、`web/app.js`、`web/style.css`），由 `include_str!` 内联进二进制。

### 用法

```powershell
mdv report.md                      # 打开一份
mdv a.md b.md c.md                 # 开三个标签
mdv reports\                       # 打开这个目录里最新的那份
mdv                                # 打开当前目录里最新的 .md
```

### 键位

| 键 | 作用 |
|---|---|
| `j` / `k` | 逐行滚动 |
| `d` / `u` | 半屏 |
| `Space` / `Shift+Space` | 整屏 |
| `g` / `G` | 到顶 / 到底并恢复跟随 |
| `f` | 切换「跟随」 |
| `y` | 复制选区的引用（`@路径:行号` + 引用块） |
| `Ctrl+P` | 快速打开（文件名/路径筛选） |
| `Ctrl+B` | 收起/展开大纲 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换标签 |
| `Ctrl+R` | 强制重载 |

## 结构

```
crates/core/     纯逻辑，无 UI 依赖，45 个单元测试
  block.rs       Markdown → 顶层块（每块独立 HTML + 行号 + 大纲）
  patch.rs       块级 diff → 游标式指令 (keep/del/ins)
  doc.rs         文件重读 → 变更检测 → 产出 Patch
  quote.rs       选区 → @path:行号 引用块
  watch.rs       notify + 合并窗口（静默 150ms，封顶 400ms）
  inbox.rs       目录里的 Markdown 清单（快速打开用）

crates/app/      wry + tao 窗口壳、IPC、标签页管理
web/             零框架前端：贴 DOM、保持滚动位置、键位
```

数据流：

```
文件变化 → notify(防抖) → 重解析 → 块哈希 diff → 指令序列
        → WebView2 只替换变化的块 → 把视口顶部的块钉回原位
```

## 诊断

```powershell
$env:MDV_DEBUG = "1"   # 每次增量更新打印 rev / total / ops
```

## 已知限制

- **松散列表是一个整块**：`- a\n\n- b` 这种带空行的列表会被 comrak 解析成**一个** `<ul>`，所以流式追加条目时会整块替换。视觉上没问题，但如果你正选中列表里的文字、而 agent 同时在往这个列表追加，选区会丢。改进方向：对列表容器做二级 diff（按 `<li>` 哈希）。
- 后台标签只静默更新状态，没有做「未读」标记。
- 单实例转发、全局热键、收件箱、历史 diff、mermaid/KaTeX 尚未实现（见 `DESIGN.md`）。

## 验收

```powershell
cargo test                                                  # 45 个单元测试
powershell -ExecutionPolicy Bypass -File scripts\live-test.ps1   # 真实流式渲染验收
```
