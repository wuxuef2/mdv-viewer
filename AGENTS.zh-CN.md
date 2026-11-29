# AGENTS.md（中文版）

本仓库的工作约定。**改代码前先读这个。**

<p><a href="AGENTS.md">English</a> · <b>简体中文</b></p>

## 语言约定

| 位置 | 语言 | 原因 |
|---|---|---|
| 代码注释（`.rs`、`.js`、`.css`、`.py`、`.ps1`） | **英文** | 仓库公开，面向贡献者 |
| 提交信息 | **英文** | 同上，也让 `git log` 风格统一 |
| 说明文档（`*.md`） | **英文为主 + `*.zh-CN.md` 配对** | 见下 |
| 界面文案（标题、toast、CLI help、空状态） | **中文** | 界面就是中文的 |
| 测试数据（`"# 标题…"`、CJK 断言） | **中文** | 它们的存在就是为了验证 CJK 处理 |
| 构建/开发者警告（`cargo:warning=…`） | **英文** | 给开发者看，不是给终端用户 |

不要把界面文案或测试数据"顺手"翻成英文，也不要把英文注释翻回中文。上面中间四行是**刻意**的。

## 提交信息

[Conventional Commits](https://www.conventionalcommits.org/)，仅英文：

```
type(scope): 祈使句主题，不加句号，72 字符内

为什么要有这个改动、之前哪里坏了、以及 reviewer 本来会问的问题。
每行 80 列换行。
```

- 在用的 scope：`core`、`app`、`web`、`ui`、`docs`、`test`、`chore`。
- 一个提交只做一件逻辑上的事；历史要可读、可二分。
- 如果改动是某个测试抓出来的，就在信息里点名（例如 "a unit test caught it"）。

## 文档

每一份面向读者的文档都有两份，顶部互相链接（`English · 简体中文`）：

```
README.md            README.zh-CN.md
CHANGELOG.md         CHANGELOG.zh-CN.md
DESIGN.md            DESIGN.zh-CN.md
docs/PUBLISHING.md   docs/PUBLISHING.zh-CN.md
docs/RELEASE-*.md    docs/RELEASE-*.zh-CN.md
```

改一侧就在**同一个提交**里改另一侧。

## 改完怎么验

```powershell
cargo test                                                    # 53 个单元测试
node --check web/app.js                                       # 只查语法，无打包步骤
powershell -ExecutionPolicy Bypass -File scripts\live-test.ps1  # 流式渲染验收
cargo build --release                                         # 顺带验证 rc.exe 生成图标
```

`scripts/live-test.ps1` 会打开窗口、在文件被读取的同时往里写——跟随模式和滚动锚定这两个主张，只有它能验证。

## 一段话架构

`mdv-core` 把 Markdown 切成顶层块，逐块渲染成 HTML 并算**只含内容**的哈希；对这些哈希做 diff 得到游标指令（`keep` / `del` / `ins`，列表再加一层 `inner`），由前端贴进 DOM。Rust 不碰像素，前端不解释 Markdown。标签页、收件箱、大纲、mermaid、单实例全部建在这条流水线上。

## 这台机器上踩过的 Windows 坑

- **PowerShell 5.1 按 ANSI 读无 BOM 的 `.ps1`**，脚本里的中文字符串会让解析器崩。要么存成带 BOM 的 UTF-8，要么整份脚本只用 ASCII（`scripts/publish.ps1` 就是为此保持纯 ASCII）。
- **`Get-Content -Raw` + `Set-Content -Encoding UTF8` 会把 UTF-8 二次损坏**。用编辑器，或用显式指定编码的 API。仓库里现在有 `scripts/apply_cmtmap.py` 就是为了绕开 shell 一行流。
- **`cl.exe` 不在 PATH，但 Windows SDK 里有 `rc.exe`**，所以 `crates/app/build.rs` 直接调 `rc.exe` 再把 `.res` 交给链接器，而不去依赖 `embed-resource`。
- 派生出的 GUI 进程会一直占着父进程的 stdout 管道；不重定向它的 stdio，调用方的 shell 就会挂住。

## 约束

- 不引入 npm / `node_modules` / 前端打包器。前端就是三个静态文件，靠 `include_str!` 内联。
- 加运行时依赖必须在提交信息里写清它换来了什么（`flate2` 只是为了把 mermaid 塞进二进制，`clap` 只为了 `--version` / `--help`）。
- release 二进制保持在 ~5MB 以内、冷启动 ~350ms 以内；这两个数是**实测**出来的，不是拍脑袋。
