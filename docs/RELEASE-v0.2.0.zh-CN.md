<p><a href="https://github.com/wuxuef2/mdv-viewer/blob/main/docs/RELEASE-v0.2.0.md">English</a> · <b>简体中文</b></p>

> 一个用 Rust 写的 Markdown 报告阅读器，为读取 agent 产出的东西而做。

代码不再是手写的，但 agent 产出的东西还是要自己读。mdv 就是为这件事做的阅读终端。

**v0.2.0 这一版让「一次失败的运行」变得可读。** 以前 `.log` 只是当文本显示：一段 traceback、一句 pytest 断言、一条 shell 的 `command not found`，看起来和普通输出没有区别。现在它们是错误：会染色、会进大纲，堆栈行归到抛它的那条错误下面。

---

## v0.2.0 新增

### 日志

- **失败命令的输出会被认成错误**：Python 的 traceback、`ModuleNotFoundError:`、`AssertionError`（含 pytest 的 `E` 标记）、Rust 的 `assertion ... failed`、`command not found`、PowerShell 的 `is not recognized as`、`npm ERR!`、`error TS2304`、以及非零 `exit status`。
- **堆栈行属于它上面那条错误**：跟着那条错误的颜色，且不进大纲，所以 30 行的 traceback 是一个整体，而不是 30 条警报。
- 精度是刻意的。行首附近的显式级别词优先，所以 `WARN` 里引用一句 `permission denied` 仍然是警告，`--ignore-shader-error=1` 仍然算 `Info`。
- 超大日志仍然只读**尾部 8MB**，并在界面上方说明省略了多少。

### 阅读

- **快速打开也能找日志**（`Ctrl+P`）：`.log` / `.txt` / `.jsonl` 和报告在同一个列表里。以前日志只能从命令行打开。
- **前进 / 后退**（`Alt+←` / `Alt+→`）：沿着走过的标签往回走，也回到你从大纲或脚注跳走之前那一段。
- **恢复关闭的标签**（`Ctrl+Shift+T`，最多 20 个）：误按 `Ctrl+W` 不再等于那份文件没了。
- **把文件拖进窗口**：拖文件夹则打开里面最新的那份报告。文件悬停在窗口上时整个窗口会点亮成拖放目标。

## 安装

下载 `mdv-v0.2.0-win64.zip`，解压，运行 `mdv.exe`。不需要安装。

需要 Windows 10/11 和系统自带的 WebView2（默认就有）。

```powershell
mdv report.md                      # 打开一份报告
mdv a.md b.md                      # 开两个标签
mdv app.log                        # 日志按级别/错误处理
mdv --diff                         # agent 刚改了什么
mdv reports\                       # 打开这个目录里最新的那份
mdv                                # 打开当前目录里最新的 .md
```

已经在运行时，再执行 `mdv other.md` 会把文件加进现有窗口并以 61ms 退出。

## 实测

| 指标 | 数值 |
|---|---|
| 冷启动（进程启动 → 窗口句柄，5 次中位数） | **217 ms** |
| 二进制（release、LTO + strip，含 mermaid） | **3.75 MB** |
| 渲染一份 10 MB 日志 | **127 ms** |
| 单元测试 | **109**（core 83 + app 26） |

关于"轻量"要说准：启动（秒级 → 毫秒级）、磁盘（400MB → 3MB）、心智负担（一个 IDE → 一个阅读器）是好上一个数量级。内存只轻 2–4 倍，因为渲染交给了 Chromium —— 换来的是 mermaid、中文排版、文本选择全都白送。

## 键位

| 键 | 作用 |
|---|---|
| `j` / `k` | 逐行滚动 |
| `d` / `u` | 半屏 |
| `Space` | 整屏 |
| `g` / `G` | 到顶 / 到底并恢复跟随 |
| `f` | 切换「跟随」 |
| `y` | 复制选区引用 |
| `/` 或 `Ctrl+F` | 文档内查找 |
| `Ctrl+P` | 快速打开：报告、日志、纯文本 |
| `Ctrl+B` | 收起/展开大纲 |
| `Ctrl+W` | 关闭当前标签 |
| `Ctrl+Shift+T` | 恢复最近关闭的标签 |
| `Ctrl+Tab` | 切换标签 |
| `Alt+←` / `Alt+→` | 后退 / 前进 |
| `Ctrl+R` | 强制重载 |

## 技术栈

Rust + `wry`/`tao`，跑在系统自带的 WebView2 上，**只用 cargo 构建**：没有 npm、没有 node_modules、没有前端打包器。前端是几个静态文件，用 `include_str!` 内联进二进制。

mermaid 的 5.49MB 包被 gzip 内嵌（1.59MB），只有真的出现图表时才解压，所以不影响启动。

## 已知限制

- **还没有 KaTeX**：`$x$` 显示为未渲染的等宽文本（分隔符靠 CSS 画回去）
- **还不能分屏**：报告和 diff 暂时无法并排；这是下一个大迭代，会单独发一版
- **还没有全局热键**：目前靠任务栏或单实例转发唤出
- 没有版本历史，没有导出 PDF

## 校验

本版本附带 `.sha256` 文件，校验方式：

```powershell
Get-FileHash .\mdv-v0.2.0-win64.zip -Algorithm SHA256
```
