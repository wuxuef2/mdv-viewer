/* mdv frontend
 *
 * 职责严格限定为三件事：
 *   1. 把 Rust 给的 HTML 贴进 DOM（最小变更，不做整篇替换）
 *   2. 变更前后保持阅读位置不动（滚动锚定）
 *   3. 键盘操作 + 选区引用
 *
 * 这里不解析任何 Markdown 语义。
 */
(function () {
  "use strict";

  const scroller = document.getElementById("scroller");
  const docEl = document.getElementById("doc");
  const titleEl = document.getElementById("title");
  const pathEl = document.getElementById("path");
  const revEl = document.getElementById("rev");
  const posEl = document.getElementById("pos");
  const jumpEl = document.getElementById("jump");
  const jumpN = document.getElementById("jumpN");
  const toastEl = document.getElementById("toast");

  const FOLLOW_THRESHOLD = 120; // px：距底小于此值即视为「跟随」

  let els = [];              // 与后端块序列一一对应的 DOM 节点
  let docPath = "";
  let stick = true;          // 是否跟随到底部（tail -f 语义）
  let pending = 0;           // 退出跟随后累积了多少次更新
  let ignoreScrollUntil = 0; // 忽略自己触发的滚动事件
  let lastInput = 0;         // 最近一次用户真实输入的时间
  let toastTimer = 0;

  const markInput = () => { lastInput = performance.now(); };

  const post = (obj) => {
    try { window.ipc.postMessage(JSON.stringify(obj)); }
    catch (e) { console.error("ipc 不可用", e); }
  };

  /* ---------------- 块构造 ---------------- */

  // Rust 只给块的纯内容，外壳由前端加：这样行号之类的位置信息
  // 不会污染内容哈希，删掉一段不会引发下游全部重渲染。
  function makeBlock(html) {
    const el = document.createElement("div");
    el.className = "blk";
    el.innerHTML = String(html);
    decorate(el);
    return el;
  }

  function decorate(el) {
    // 表格要包一层横向滚动容器（不能加在 .blk 上，否则会破坏行号定位）
    el.querySelectorAll("table").forEach((t) => {
      const p = t.parentElement;
      if (p && p.classList.contains("table-wrap")) return;
      const box = document.createElement("div");
      box.className = "table-wrap";
      t.replaceWith(box);
      box.appendChild(t);
    });

    // 代码块语言角标
    el.querySelectorAll("pre > code").forEach((c) => {
      const m = /(?:^|\s)language-([\w+#.-]+)/.exec(c.className || "");
      if (m) c.parentElement.dataset.lang = m[1];
    });
  }

  function applyTailDraft(flag) {
    els.forEach((el) => el.classList.remove("draft-tail"));
    if (flag && els.length) els[els.length - 1].classList.add("draft-tail");
  }

  /* ---------------- toast ---------------- */

  function toast(msg) {
    toastEl.textContent = String(msg);
    toastEl.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toastEl.hidden = true; }, 1800);
  }

  /* ---------------- 滚动与跟随 ---------------- */

  function atBottom() {
    return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= FOLLOW_THRESHOLD;
  }

  function scrollToBottom() {
    ignoreScrollUntil = performance.now() + 200;
    scroller.scrollTop = scroller.scrollHeight;
    // content-visibility 会让新插入块的布局在下一帧才确定，再钉一次
    requestAnimationFrame(() => {
      if (!stick) return;
      ignoreScrollUntil = performance.now() + 200;
      scroller.scrollTop = scroller.scrollHeight;
    });
  }

  function setStick(v) {
    stick = v;
    if (v) { pending = 0; jumpEl.hidden = true; }
  }

  function updateProgress() {
    const total = scroller.scrollHeight - scroller.clientHeight;
    const pct = total > 8 ? Math.round((scroller.scrollTop / total) * 100) : 100;
    posEl.textContent = Math.max(0, Math.min(100, pct)) + "%";
  }

  scroller.addEventListener("scroll", () => {
    updateProgress();
    if (performance.now() < ignoreScrollUntil) return;
    if (atBottom()) {
      setStick(true);
      return;
    }
    // 只有用户真的操作过（滚轮 / 键盘 / 拖动滚动条）才退出跟随。
    // 浏览器因内容插入做的滚动补偿，不该被误判成「用户在往上翻」。
    if (performance.now() - lastInput < 600) setStick(false);
  }, { passive: true });

  window.addEventListener("wheel", markInput, { passive: true });
  scroller.addEventListener("mousedown", markInput, { passive: true });

  jumpEl.addEventListener("click", () => { setStick(true); scrollToBottom(); });

  /* ---------------- 滚动锚定 ---------------- */

  function topVisibleIndex() {
    for (let i = 0; i < els.length; i++) {
      if (els[i].getBoundingClientRect().bottom > 4) return i;
    }
    return els.length - 1;
  }

  function captureAnchor() {
    if (stick || els.length === 0) return null;
    const i = topVisibleIndex();
    const el = els[i];
    if (!el) return null;
    return { el, index: i, top: el.getBoundingClientRect().top };
  }

  function restoreAnchor(anchor) {
    if (!anchor) return;
    const { el, top, index } = anchor;
    const target = el.isConnected ? el : els[Math.min(index, els.length - 1)];
    if (!target) return;
    const delta = target.getBoundingClientRect().top - top;
    if (Math.abs(delta) > 0.5) {
      ignoreScrollUntil = performance.now() + 150;
      scroller.scrollTop += delta;
    }
  }

  /* ---------------- 渲染 ---------------- */

  function open(msg) {
    docPath = msg.path || "";
    titleEl.textContent = msg.title || "（无标题）";
    pathEl.textContent = docPath;
    document.title = (msg.title || "mdv") + " — mdv";

    const frag = document.createDocumentFragment();
    els = (msg.blocks || []).map((html) => {
      const el = makeBlock(html);
      frag.appendChild(el);
      return el;
    });
    docEl.replaceChildren(frag);

    revEl.textContent = "rev " + (msg.rev || 0);
    applyTailDraft(msg.tailDraft);

    // 打开时回到顶部；只有当这份文档「正在被写」时才跟随到底部。
    // 否则读历史报告会一打开就停在结尾。
    if (msg.tailDraft) {
      setStick(true);
      scrollToBottom();
    } else {
      setStick(false);
      scroller.scrollTop = 0;
      pending = 0;
      jumpEl.hidden = true;
    }
    updateProgress();
  }

  function patch(msg) {
    const anchor = captureAnchor();
    let cursor = 0;

    for (const op of msg.ops || []) {
      if (op.op === "keep") {
        cursor += op.n;
      } else if (op.op === "del") {
        els.splice(cursor, op.n).forEach((el) => el.remove());
      } else if (op.op === "ins") {
        const ref = els[cursor] || null;
        const nodes = op.blocks.map(makeBlock);
        const frag = document.createDocumentFragment();
        nodes.forEach((n) => frag.appendChild(n));
        docEl.insertBefore(frag, ref);
        els.splice(cursor, 0, ...nodes);
        cursor += nodes.length;
      }
    }

    revEl.textContent = "rev " + (msg.rev || 0);
    applyTailDraft(msg.tailDraft);

    if (msg.total !== undefined && els.length !== msg.total) {
      // 指令流和实际 DOM 对不上 —— 与其带着错误继续，不如整篇重来
      console.warn("块数量不一致，请求重载:", els.length, "!=", msg.total);
      post({ cmd: "resync" });
      return;
    }

    if (stick) {
      scrollToBottom();
    } else {
      restoreAnchor(anchor);
      pending += 1;
      jumpN.textContent = String(pending);
      jumpEl.hidden = false;
    }
    updateProgress();
  }

  function empty() {
    els = [];
    docEl.replaceChildren();
    titleEl.textContent = "没有找到报告";
    pathEl.textContent = "";
    revEl.textContent = "";
    posEl.textContent = "";
    const hint = document.createElement("div");
    hint.className = "blk";
    hint.innerHTML =
      "<h1>没有找到 Markdown 报告</h1>" +
      "<p>用法：<code>mdv &lt;某个.md&gt;</code>　或　<code>mdv &lt;报告目录&gt;</code>（自动打开最新的那份）</p>" +
      "<p>无参数时会在当前目录找最近修改的 <code>.md</code>。</p>" +
      "<h2>键位</h2>" +
      "<ul>" +
      "<li><code>j</code>/<code>k</code> 逐行　<code>d</code>/<code>u</code> 半屏　<code>g</code>/<code>G</code> 首尾</li>" +
      "<li><code>f</code> 切换跟随　<code>y</code> 复制选区引用　<code>Ctrl+R</code> 重载</li>" +
      "</ul>";
    docEl.appendChild(hint);
    els = [hint];
  }

  /* ---------------- 对外 API ---------------- */

  window.mdv = {
    open(msg) {
      try { open(msg); } catch (e) { toast("渲染失败: " + e.message); console.error(e); }
    },
    patch(msg) {
      try { patch(msg); } catch (e) { toast("增量更新失败: " + e.message); console.error(e); }
    },
    empty,
    toast,
  };

  /* ---------------- 选区 → 引用 ---------------- */

  function nearestBlock(node) {
    let n = node && node.nodeType === 3 ? node.parentNode : node;
    while (n && n !== docEl) {
      if (n.classList && n.classList.contains("blk")) return n;
      n = n.parentNode;
    }
    return null;
  }

  function copyQuote() {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed) { toast("先选中一段文字"); return; }

    const text = sel.toString().replace(/\s+$/, "");
    if (!text) { toast("选区是空的"); return; }

    const blk = nearestBlock(sel.anchorNode);
    const index = blk ? els.indexOf(blk) : -1;
    // 只报「第几块」，行号由 Rust 用当前文档状态查，永远不会过期
    post({ cmd: "quote", index, text });
  }

  /* ---------------- 键位 ---------------- */

  const LINE = 62;

  document.addEventListener("keydown", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA") return;

    const page = scroller.clientHeight * 0.85;
    const k = e.key;

    if (e.ctrlKey && (k === "r" || k === "R")) { post({ cmd: "reload" }); e.preventDefault(); return; }
    if (e.ctrlKey || e.metaKey || e.altKey) return;

    if (k === "j" || k === "k" || k === "d" || k === "u" || k === " " || k === "g") markInput();

    switch (k) {
      case "j": scroller.scrollBy(0, LINE); break;
      case "k": scroller.scrollBy(0, -LINE); break;
      case "d": scroller.scrollBy(0, page / 2); break;
      case "u": scroller.scrollBy(0, -page / 2); break;
      case " ": scroller.scrollBy(0, e.shiftKey ? -page : page); e.preventDefault(); break;
      case "g": scroller.scrollTop = 0; break;
      case "G": setStick(true); scrollToBottom(); break;
      case "f":
        setStick(!stick);
        if (stick) scrollToBottom();
        toast(stick ? "跟随中" : "已暂停跟随");
        break;
      case "y": copyQuote(); return;
      case "Escape": window.getSelection().removeAllRanges(); return;
      default: return;
    }

    // 键盘滚动之后也要重新判定一次跟随
    requestAnimationFrame(() => { if (atBottom()) setStick(true); });
  });

  /* ---------------- 启动 ---------------- */

  function boot() { post({ cmd: "ready" }); }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
