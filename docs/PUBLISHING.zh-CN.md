# 发布状态

<p><a href="PUBLISHING.md">English</a> · <b>简体中文</b></p>

## 现在到哪一步了

| 项 | 状态 |
|---|---|
| 仓库 | ✅ <https://github.com/wuxuef2/mdv-viewer>（公开） |
| 代码 | ✅ 已推送，`main` 跟踪 `origin/main` |
| Tag | ✅ `v0.1.0` 已推送 |
| 发布工件 | ✅ 本地已生成：`dist/mdv-v0.1.0-win64.zip` + `.sha256` |
| 发布说明 | ✅ `docs/RELEASE-v0.1.0.zh-CN.md` |
| **GitHub Release** | ❌ **还没发布** —— 需要走下面两条路之一 |

代码已经全部发布，只差 Release 这个对象本身和它的二进制附件。建 Release、传附件都走 GitHub API，SSH key 做不到。

---

## 路线 A：点两下（不需要 token）

1. 打开 <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.1.0>
2. 标题：`mdv v0.1.0`
3. 正文：粘贴 [`docs/RELEASE-v0.1.0.zh-CN.md`](RELEASE-v0.1.0.zh-CN.md) 的内容（想要英文正文就粘 `RELEASE-v0.1.0.md`）
4. 附件：从 `dist\` 拖入
   - `mdv-v0.1.0-win64.zip`
   - `mdv-v0.1.0-win64.zip.sha256`
5. 发布

## 路线 B：交给脚本

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic，勾 repo
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush
```

它会打包、建 Release、上传 zip 和校验文件。没有 token 时也会把打包做完并打印手动步骤。

---

## 以后发新版本

```powershell
# 1. 改 Cargo.toml 的版本号，更新 CHANGELOG（中英两份）
# 2. 打 tag 并推送
git tag -a v0.1.1 -m "mdv v0.1.1"
git push origin main && git push origin v0.1.1
# 3. 发 Release（上面路线 A 或 B，换成新 tag 与说明）
```

## 发布后建议

- 仓库描述：脚本会写英文的，想改中文上去网页改
- Topics：`rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- README 已经指向 `assets/icon-256.png`，仓库首页会自动显示图标
