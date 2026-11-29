# 发布状态与剩下的一步

<p><a href=PUBLISHING.md>English</a> · <b>简体中文</b></p>

## 现在的状态

| 项 | 状态 |
|---|---|
| 代码 | 30 个提交，工作区干净 |
| Tag | `v0.1.0` 打在 HEAD 上 |
| 远端 | `origin = git@github.com:wuxuef2/mdv-viewer.git`（SSH） |
| SSH 认证 | ✅ 通过（`Hi wuxuef2! You've successfully authenticated`） |
| GitHub 仓库 | ❌ **不存在** — `mdv-viewer` 返回 404 |
| 发布工件 | ✅ `dist/mdv-v0.1.0-win64.zip`（2.35 MB）+ `.sha256` |
| 发布说明 | ✅ `docs/RELEASE-v0.1.0.md` |
| 一键脚本 | ✅ `scripts/publish.ps1`（已演练：打包、无 token 提示、手动步骤输出） |

**为什么卡住**：`git push` 只能推到**已存在**的仓库；而"创建仓库"和"上传 release 资产"都是 GitHub **API** 操作，SSH key 解决不了。

所以只差**两个 API 动作**：

1. `POST /user/repos` —— 建仓库 `wuxuef2/mdv-viewer`（public）
2. `POST /repos/.../releases` + `POST uploads.github.com/.../assets` —— 发 Release 并上传 zip

---

## 路线 A：给我一个 token，一条命令做完

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic，勾 repo
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1
```

脚本会依次：编译 → 打包 → （仓库不存在则创建）→ SSH 推送 `main` 与 `v0.1.0` → 创建 Release → 上传 zip 与 `.sha256`。

只补做 Release（仓库已存在时）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush
```

## 路线 B：你自己点两下

1. 打开 <https://github.com/new>
   - Repository name: `mdv-viewer`
   - **Public**
   - **不要**勾 "Add a README file" / "Add .gitignore" / "Choose a license"（否则首次 push 会冲突）
2. 建好后告诉我，我用 SSH 推代码和 tag（这一步不需要 token）：

```powershell
git push -u origin main
git push origin v0.1.0
```

3. 发布 Release（也需要你点，因为上传资产走 API）：

   打开 <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.1.0>

   - Title: `mdv v0.1.0`
   - 正文：粘贴 `docs/RELEASE-v0.1.0.md`
   - 附件：拖入 `dist/mdv-v0.1.0-win64.zip` 和 `dist/mdv-v0.1.0-win64.zip.sha256`

---

## 手动命令备查（不想用脚本时）

```powershell
cd C:\Users\huangwenjun\Documents\wuxuef\viewer

# 1. 建仓库（网页做，或用 API）
# 2. 推送
git push -u origin main
git push origin v0.1.0

# 3. 打包（脚本已经产出一份，需要重做时）
cargo build --release
$stage = "dist\mdv-v0.1.0-win64"
New-Item -ItemType Directory -Path $stage -Force | Out-Null
Copy-Item "target\release\mdv.exe" $stage
Copy-Item README.md, LICENSE, CHANGELOG.md $stage
Compress-Archive -Path $stage -DestinationPath "dist\mdv-v0.1.0-win64.zip" -Force
Get-FileHash "dist\mdv-v0.1.0-win64.zip" -Algorithm SHA256
```

## 发布后建议改一下的地方

- 仓库描述（脚本用的是英文，网页上可改成中文）
- 加 Topics：`rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- README 顶部的图标已经指向 `assets/icon-256.png`，公开后会自动显示
