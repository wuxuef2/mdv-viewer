/* mdv UI strings and the language switch.
 *
 * Loaded as its own <script> before app.js, so everything here is a plain global
 * that app.js can call without a module system. The dictionary is duplicated in
 * Rust (crates/app/src/i18n.rs) for the handful of strings Rust emits; see
 * AGENTS.md for why there is no shared resource file.
 */
(function () {
  "use strict";

  var I18N = {
    zh: {
      "btn.quick": "⌕ 打开",
      "btn.quickTitle": "快速打开  Ctrl+P",
      "btn.side": "☰ 大纲",
      "btn.sideTitle": "大纲  Ctrl+B",
      "btn.wrapTitle": "代码块折行 (Alt+Z)",
      "wrap.on": "已折行",
      "wrap.off": "不折行",
      "toast.wrapOn": "代码块已折行",
      "toast.wrapOff": "代码块保持原始列宽",
      "btn.langTitle": "界面语言（自动 → 中文 → English）",
      "theme.auto": "外观：自动",
      "theme.light": "外观：浅色",
      "theme.dark": "外观：深色",
      "theme.hint": "点击切换",

      "side.files": "文件",
      "tree.newFileTitle": "新建文件  Ctrl+N",
      "tree.newName": "新文件名（自动补 .md，Enter 新建，Esc 取消）",
      "edit.toggle": "编辑",
      "edit.done": "完成",
      "edit.toggleTitle": "编辑这份 Markdown  Ctrl+E",
      "edit.doneTitle": "回到阅读  Ctrl+E",
      "edit.placeholder": "在这里起稿…（Ctrl+S 保存，Ctrl+E 回到阅读）",
      "edit.unsaved": "未保存",
      "side.outline": "大纲",

      "jump.suffix": "条更新",

      "quick.placeholder": "输入文件名、路径，或直接粘贴完整路径…（↑↓ 选择，Enter 打开，Esc 关闭）",
      "quick.noMatch": "没有匹配的文件",
      "quick.symbolPlaceholder": "跳转到标题…（↑↓ 选择，Enter 跳转，Esc 关闭）",

      "tree.empty": "（这个目录里没有可以打开的文件）",
      "tree.unread": "上次看过之后又改过",
      "outline.empty": "（这份报告没有标题）",
      "outline.lineTip": "第 {n} 行",

      "tab.streaming": "正在写入",
      "tab.close": "关闭  Ctrl+W",
      "tab.menu.copyPath": "复制路径",
      "tab.menu.copyRelative": "复制相对路径",
      "tab.menu.reveal": "打开所在目录",

      "toast.selectFirst": "先选中一段文字",
      "toast.selectionEmpty": "选区是空的",
      "toast.following": "跟随中",
      "toast.paused": "已暂停跟随",
      "toast.renderFailed": "渲染失败: ",
      "toast.zoom": "缩放 {n}%",
      "toast.patchFailed": "增量更新失败: ",
      "toast.noClosedTab": "没有可恢复的标签了",

      "error.render": "（此块渲染失败）",

      "drop.hint": "松开即可打开（报告、日志、代码，或文件夹里最新的一份）",

      "empty.title": "没有打开的报告",
      "empty.hint": "点右上角「⌕ 打开」或按 Ctrl+P 挑一份。",
      "empty.usage": "也可以从命令行：mdv 某个.md、mdv 源码文件 或 mdv 报告目录",
      "empty.keys": "键位",
      "empty.keys1": "j / k 逐行　d / u 半屏　g / G 首尾　Ctrl+= / Ctrl+- 缩放",
      "empty.keys2": "f 切换跟随　y 复制选区引用",
      "empty.keys3": "Ctrl+P 快速打开　Ctrl+Shift+O 跳标题　Ctrl+F 查找　Ctrl+Shift+E 文件树　Ctrl+B 侧栏　Ctrl+W 关标签",

      "lang.auto": "自动",
      "lang.zh": "中文",
      "lang.en": "EN",

      "diff.empty": "工作区没有改动",
      "diff.binary": "二进制文件，无文本差异",
      "diff.status.modified": "已修改",
      "diff.status.added": "新增",
      "diff.status.deleted": "删除",
      "diff.status.renamed": "重命名",
      "diff.status.binary": "二进制",
      "diff.renamedFrom": "来自",
      "diff.oldSide": "（已删除行）",
      "diff.hint": "点行号可复制引用",
      "plain.truncated": "已省略前面的",
      "code.truncated": "文件太大，省略了后面的",
      "ref.open": "打开 {path}:{line}",
      "ruler.mark": "第 {n} 行（点击跳转）",
      "ruler.jump": "跳到第 {n} 行",
      "find.placeholder": "在文档中查找…",
      "find.case": "区分大小写",
      "find.word": "全词匹配",
      "find.regex": "正则表达式",
      "find.optionKey": "Alt+C / Alt+W / Alt+R",
      "find.invalid": "正则无效",
      "find.none": "无匹配",
      "find.prev": "上一个 (Shift+Enter)",
      "find.next": "下一个 (Enter)",
      "find.close": "关闭 (Esc)",
      "code.copy": "复制代码"
    },

    en: {
      "btn.quick": "⌕ Open",
      "btn.quickTitle": "Quick open  Ctrl+P",
      "btn.side": "☰ Outline",
      "btn.sideTitle": "Outline  Ctrl+B",
      "btn.wrapTitle": "Wrap code lines (Alt+Z)",
      "wrap.on": "wrapped",
      "wrap.off": "not wrapped",
      "toast.wrapOn": "Code lines wrap now",
      "toast.wrapOff": "Code keeps its original columns",
      "btn.langTitle": "UI language (auto → Chinese → English)",
      "theme.auto": "Appearance: auto",
      "theme.light": "Appearance: light",
      "theme.dark": "Appearance: dark",
      "theme.hint": "click to switch",

      "side.files": "Files",
      "tree.newFileTitle": "New file  Ctrl+N",
      "tree.newName": "New file name (.md is added if missing)",
      "edit.toggle": "Edit",
      "edit.done": "Done",
      "edit.toggleTitle": "Edit this Markdown file  Ctrl+E",
      "edit.doneTitle": "Back to reading  Ctrl+E",
      "edit.placeholder": "Draft here… (Ctrl+S saves, Ctrl+E goes back to reading)",
      "edit.unsaved": "unsaved",
      "side.outline": "Outline",

      "jump.suffix": "updates",

      "quick.placeholder": "Filter by name or path, or paste a full path… (↑↓ to select, Enter to open, Esc to close)",
      "quick.noMatch": "No matching files",
      "quick.symbolPlaceholder": "Go to heading… (↑↓ to select, Enter to jump, Esc to close)",

      "tree.empty": "(nothing in this folder that this window can open)",
      "tree.unread": "changed since you last opened it",
      "outline.empty": "(this report has no headings)",
      "outline.lineTip": "line {n}",

      "tab.streaming": "still being written",
      "tab.close": "Close  Ctrl+W",
      "tab.menu.copyPath": "Copy Path",
      "tab.menu.copyRelative": "Copy Relative Path",
      "tab.menu.reveal": "Reveal in File Explorer",

      "toast.selectFirst": "Select some text first",
      "toast.selectionEmpty": "The selection is empty",
      "toast.following": "Following",
      "toast.paused": "Follow paused",
      "toast.renderFailed": "Render failed: ",
      "toast.zoom": "Zoom {n}%",
      "toast.patchFailed": "Incremental update failed: ",
      "toast.noClosedTab": "No closed tab left to restore",

      "error.render": "(this block failed to render)",

      "drop.hint": "Drop to open (a report, a log, code, or the newest file in a folder)",

      "empty.title": "No report open",
      "empty.hint": "Click “⌕ Open” in the top right, or press Ctrl+P.",
      "empty.usage": "From a terminal: mdv some-report.md, mdv a source file, or mdv some-directory",
      "empty.keys": "Keys",
      "empty.keys1": "j / k line　d / u half page　g / G top and bottom　Ctrl+= / Ctrl+- zoom",
      "empty.keys2": "f toggle follow　y copy selection as a quote",
      "empty.keys3": "Ctrl+P quick open　Ctrl+Shift+O go to heading　Ctrl+F find　Ctrl+Shift+E file tree　Ctrl+B sidebar　Ctrl+W close tab",

      "lang.auto": "Auto",
      "lang.zh": "中文",
      "lang.en": "EN",

      "diff.empty": "No uncommitted changes",
      "diff.binary": "binary file, no textual diff",
      "diff.status.modified": "modified",
      "diff.status.added": "added",
      "diff.status.deleted": "deleted",
      "diff.status.renamed": "renamed",
      "diff.status.binary": "binary",
      "diff.renamedFrom": "from",
      "diff.oldSide": " (removed line)",
      "diff.hint": "click a line number to copy a reference",
      "plain.truncated": "earlier content skipped - showing the last",
      "code.truncated": "file too large, skipped the last",
      "ref.open": "Open {path}:{line}",
      "ruler.mark": "line {n} (click to jump)",
      "ruler.jump": "Jumped to line {n}",
      "find.placeholder": "Find in document…",
      "find.case": "Match case",
      "find.word": "Whole word",
      "find.regex": "Regular expression",
      "find.optionKey": "Alt+C / Alt+W / Alt+R",
      "find.invalid": "Invalid regex",
      "find.none": "no match",
      "find.prev": "Previous (Shift+Enter)",
      "find.next": "Next (Enter)",
      "find.close": "Close (Esc)",
      "code.copy": "Copy code"
    }
  };

  var code = "zh";
  var pref = "auto";

  /** Translate a key. Unknown keys come back verbatim so gaps are visible. */
  function T(key) {
    var table = I18N[code] || I18N.zh;
    var value = table[key];
    return value === undefined ? key : value;
  }

  /** T with {name} placeholders filled in. */
  function TF(key, vars) {
    return T(key).replace(/\{(\w+)\}/g, function (_, name) {
      return vars && vars[name] !== undefined ? vars[name] : "{" + name + "}";
    });
  }

  /** Apply the current language to every static element carrying data-i18n. */
  function paintStatic() {
    document.querySelectorAll("[data-i18n]").forEach(function (el) {
      var key = el.getAttribute("data-i18n");
      var attr = el.getAttribute("data-i18n-attr");
      if (attr) el.setAttribute(attr, T(key));
      else el.textContent = T(key);
    });

    var btn = document.getElementById("btn-lang");
    if (btn) {
      btn.textContent = T("lang." + pref);
      btn.title = T("btn.langTitle");
      btn.classList.toggle("on", pref !== "auto");
    }

    // The theme button's tooltip is localized too, and theme.js owns it.
    if (window.MDV_paintTheme) window.MDV_paintTheme();
  }

  /**
   * Switch language. `nextCode` is "zh" or "en"; `nextPref` is auto/zh/en and
   * only drives the button label.
   */
  function setLang(nextCode, nextPref) {
    if (nextCode === "zh" || nextCode === "en") code = nextCode;
    if (nextPref) pref = nextPref;
    paintStatic();
    document.documentElement.lang = code === "zh" ? "zh-CN" : "en";
  }

  // Expose the few things app.js needs; the rest stays private.
  window.MDV_T = T;
  window.MDV_TF = TF;
  window.MDV_setLang = setLang;
  window.MDV_paintStatic = paintStatic;

  document.addEventListener("DOMContentLoaded", function () {
    var btn = document.getElementById("btn-lang");
    if (!btn) return;
    btn.addEventListener("click", function () {
      window.ipc.postMessage(JSON.stringify({ cmd: "set-lang", value: "cycle" }));
    });
    paintStatic();
  });
})();
