<p><a href=RELEASE-v0.1.0.md>English</a> · <b>简体中文</b></p>

> A lightweight Markdown report viewer in Rust, built for reading agent-generated reports.
>
> 面向 agent 工作流的 Markdown 报告阅读器。

不再开 VS Code，但每天要读几十份 agent 产出的 Markdown —— mdv 就是那台阅读终端。

---

## 这个版本解决什么

| 你的痛点 | mdv 的做法 |
|---|---|
| 为读 2000 字启动一个 1GB 的编辑器 | 独立小窗口，冷启动 306ms |
| agent 正在写，页面要么不刷新要么乱跳 | **块级 + 列表项级增量渲染 + 滚动锚定**，边写边读不闪不跳 |
| 读到一半被自动刷新拽走 | 距底才跟随；你一往上滚就停，只提示「↓ N 条更新」 |
| 一份报告几千行找不到位置 | 左侧**大纲**随滚动高亮，点击跳转 |
| 一天十几份报告，不知道哪些没看 | 左侧**收件箱**按时间倒序列出，未读打橙点 |
| 几份报告来回对照 | **多标签**，各自记住阅读位置 |
| 报告里有流程图、时序图 | **mermaid 直接渲染**，语法错误时降级成源码 |
| agent 说「报告写好了」 | `mdv report.md` **直接塞进已开的窗口**（61ms），不弹新窗 |
| 读完要回话，却要手打上下文 | 选中按 `y` → `@路径:行号` + 引用块进剪贴板 |

## 安装

下载 `mdv-v0.1.0-win64.zip`，解压，双击 `mdv.exe`。无需安装。

需要 Windows 10/11 与系统自带的 WebView2（默认已有）。

```powershell
mdv report.md                      # 打开一份
mdv a.md b.md                      # 开两个标签
mdv reports\                       # 打开目录里最新的那份
mdv                                # 打开当前目录里最新的 .md
```

已在运行时，再次执行 `mdv other.md` 会把文件加进现有窗口然后自己退出（实测 61ms）。

## 实测

| 指标 | 数值 |
|---|---|
| 冷启动（进程 → 窗口出现） | **306 ms** |
| 二进制（release，LTO + strip，含 mermaid） | **3.2 MB** |
| 二次启动转发 | **61 ms**，进程数始终为 1 |
| 常驻私有内存 | **233 MB**（主体 37 + WebView2 196） |
| 单元测试 | **60 个** |

关于「轻」，把话说准：比 VS Code 轻的是**启动**（秒 → 毫秒）、**磁盘**（400MB → 3MB）、**心智负担**（IDE → 一台阅读器）。内存只轻 2–4 倍，不是数量级 —— 因为渲染交给了 Chromium，换来的是 mermaid、中文排版、文本选择全部白送。

## 键位

| 键 | 作用 |
|---|---|
| `j` / `k` | 逐行滚动 |
| `d` / `u` | 半屏 |
| `Space` | 整屏 |
| `g` / `G` | 到顶 / 到底并恢复跟随 |
| `f` | 切换「跟随」 |
| `y` | 复制选区的引用 |
| `Ctrl+P` | 快速打开 |
| `Ctrl+B` | 收起/展开侧栏 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+Tab` | 切换标签 |

## 技术栈

Rust + `wry`/`tao`（系统 WebView2），**纯 cargo 构建**：没有 npm、没有 node_modules、没有前端打包步骤。前端是三个静态文件，由 `include_str!` 内联进二进制。

mermaid 的 5.49MB bundle 是 gzip 内嵌（1.59MB）并在首次出现图表时才解压注入的，所以启动不受影响。

## 已知限制

- **公式未接入 KaTeX**：`$x$` 显示为未渲染的等宽文本（分隔符已还原）
- **全局热键尚未实现**，目前靠任务栏 / 单实例转发唤出
- 历史版本 diff 未实现

## 校验

本 Release 附带 `.sha256` 文件，下载后可用：

```powershell
Get-FileHash .\mdv-v0.1.0-win64.zip -Algorithm SHA256
```
