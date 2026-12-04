# 发布状态

<p><a href="PUBLISHING.md">English</a> · <b>简体中文</b></p>

## 现在到哪一步了

**v0.4.0 已发布。**

| 项 | 状态 |
|---|---|
| 仓库 | ✅ <https://github.com/wuxuef2/mdv-viewer>（公开） |
| 代码 | ✅ 已推送，`main` 跟踪 `origin/main` |
| Tag | ✅ `v0.1.0`、`v0.2.0`、`v0.3.0`、`v0.4.0` 已推送 |
| 发布工件 | ✅ 本地 + 已上传：`mdv-v0.4.0-win64.zip`（2,799,749 B）+ `.sha256` |
| 发布说明 | ✅ `docs/RELEASE-v0.4.0.md`（就是 Release 正文，8,076 字符） |
| **GitHub Release（v0.4.0）** | ✅ 已发布 —— <https://github.com/wuxuef2/mdv-viewer/releases/tag/v0.4.0> |

从 GitHub 回下载的 zip 与 `dist\` 里的逐字节相同
（sha256 `842477374CF26404995F5AF8E2DCF8A2348C9ED43BAC396CCC33C365AB953744`），上传没有二次编码。

发布页上还有 v0.2.0 和 v0.1.0。v0.1.0 的二进制**没有** diff 视图、语法高亮、主题切换、
日志视图、查找、链接处理、复制按钮和源码阅读；建议把它标成 Pre-release 或删掉，免得有人下错。

---

## 最近几版是怎么发的（以及为什么没用脚本）

`scripts/publish.ps1` 的构建、打包、推送都正常，**卡在发布那一步**：十分钟没有任何输出，也没有请求到达 GitHub。改用两次 API 调用来发，并且把那条路做成了脚本；v0.4.0 也是这么发的（token + `release-payload.py` + `POST /releases` + 两次上传）。粘到会话里的 token 记得吊销，已经发出去的 release 不受影响：

```powershell
python scripts\release-payload.py v0.3.0          # -> %TEMP%\mdv-release-v0.3.0.json

# 建 Release（HTTP 201 返回带 id 的 upload_url）
curl.exe -sS -X POST `
  -H "Authorization: Bearer $env:GITHUB_TOKEN" `
  -H "Accept: application/vnd.github+json" `
  -H "Content-Type: application/json; charset=utf-8" `
  --data-binary "@$env:TEMP\mdv-release-v0.3.0.json" `
  https://api.github.com/repos/wuxuef2/mdv-viewer/releases

# 逐个上传附件到 <upload_url>?name=<文件名>
curl.exe -sS -X POST -H "Authorization: Bearer $env:GITHUB_TOKEN" `
  -H "Content-Type: application/octet-stream" `
  --data-binary "@dist\mdv-v0.3.0-win64.zip" `
  "https://uploads.github.com/repos/wuxuef2/mdv-viewer/releases/<id>/assets?name=mdv-v0.3.0-win64.zip"
```

v0.3.0 就是这么发的：建 Release、传两个附件，一分钟内完成。

**别用 PowerShell 的 `ConvertTo-Json` 拼这个请求体**：v0.2.0 被它坑了两次——`Get-Content` 把 UTF-8 说明当 ANSI 读（中文变乱码），`ConvertTo-Json` 又把正文包成 `{"value": ...}`，GitHub 直接 422。`scripts/release-payload.py` 存在的唯一理由就是这个。

---

## 路线 A：点两下（不需要 token）

1. 打开 <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.4.0>
2. 标题：`mdv v0.4.0`
3. 正文：粘贴 [`docs/RELEASE-v0.4.0.zh-CN.md`](RELEASE-v0.4.0.zh-CN.md) 的内容（想要英文正文就粘 `RELEASE-v0.4.0.md`）
4. 附件：从 `dist\` 拖入
   - `mdv-v0.4.0-win64.zip`
   - `mdv-v0.4.0-win64.zip.sha256`
5. 发布

## 路线 B：交给脚本

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic，勾 repo
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush -Version v0.4.0
```

它会打包、建 Release、上传 zip 和校验文件。没有 token 时也会把打包做完并打印手动步骤。**如果发布那一步又卡住**，就用上面那两条 `curl.exe`——它们在本机验证过。

---

## 以后发新版本

```powershell
# 1. 改 Cargo.toml 的版本号，更新 CHANGELOG（中英两份）
# 2. 写 docs/RELEASE-v<版本>.md 以及它的 .zh-CN.md 成对文件
# 3. 打 tag 并推送
git tag -a v0.4.0 -m "mdv v0.4.0"
git push origin main && git push origin v0.4.0
# 4. 发 Release（上面路线 A 或 B，换成新 tag 与说明）
```

## 发布后建议

- 仓库描述：脚本会写英文的，想改中文上去网页改
- Topics：`rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- README 已经指向 `assets/icon-256.png`，仓库首页会自动显示图标
