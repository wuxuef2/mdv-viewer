/* mdv frontend
 *
 * Scope is deliberately limited to four things:
 *   1. put the HTML Rust produces into the DOM, minimally, never replacing the whole article
 *   2. keep the reading position stable across updates (scroll anchoring) plus follow mode
 *   3. the tab strip, outline and quick-open UI
 *   4. keyboard handling and selection quotes
 *
 * No Markdown semantics are interpreted here.
 */
(function () {
  "use strict";

  // Provided by i18n.js, which is loaded before this file.
  var T = window.MDV_T;
  var TF = window.MDV_TF;

  const scroller = document.getElementById("scroller");
  const docEl = document.getElementById("doc");
  const tabstrip = document.getElementById("tabstrip");
  const treeEl = document.getElementById("tree");
  const outlineEl = document.getElementById("outline");
  const relpathEl = document.getElementById("relpath");
  const revEl = document.getElementById("rev");
  const posEl = document.getElementById("pos");
  const pinEl = document.getElementById("pinbar");
  const rulerEl = document.getElementById("ruler");
  const jumpEl = document.getElementById("jump");
  const jumpN = document.getElementById("jumpN");
  const toastEl = document.getElementById("toast");
  const quickEl = document.getElementById("quick");
  const quickInput = document.getElementById("quick-input");
  const quickList = document.getElementById("quick-list");
  const btnQuick = document.getElementById("btn-quick");
  const btnSide = document.getElementById("btn-side");
  const dropzoneEl = document.getElementById("dropzone");
  const editorEl = document.getElementById("editor");
  const btnWrap = document.getElementById("btn-wrap");
  const btnEdit = document.getElementById("btn-edit");
  const btnNew = document.getElementById("btn-new");
  const newNameEl = document.getElementById("new-name");
  const dirtyEl = document.getElementById("dirty");

  const FOLLOW_THRESHOLD = 120; // px: closer than this to the bottom counts as "following"

  let els = [];              // DOM nodes mirroring the backend's block sequence
  let tabs = [];             // [{id,title,path,rev,streaming}]
  let activeTab = 0;
  let outline = [];    // [{level,text,line,block}]
  let lineStarts = []; // [start,end] per block, for path:line references
  let docPath = "";
  let stick = true;
  let pending = 0;           // updates accumulated since follow mode was left
  let ignoreScrollUntil = 0;
  let lastInput = 0;
  let toastTimer = 0;

  // Reading position per tab, stored as a ratio so a resize does not skew it
  const tabScroll = new Map();

  const markInput = () => { lastInput = performance.now(); };
  const post = (obj) => {
    try { window.ipc.postMessage(JSON.stringify(obj)); }
    catch (e) { console.error("ipc unavailable", e); }
  };
  const basename = (p) => String(p || "").split("/").pop();

  // A line number is a reference to a source line, which is the whole point of
  // reading here rather than in a terminal. Click to copy it: in a diff the path
  // is the row's file, in a log or a source tab it is the document's own path.
  document.addEventListener("click", (e) => {
    const no = e.target.closest ? e.target.closest(".dno") : null;
    if (!no) return;
    const line = no.dataset.line;
    if (!line) return;
    const row = no.closest("tr");
    const file = row ? row.dataset.file : "";
    const target = file || (no.classList.contains("plno") ? docPath : "");
    if (!target) return;
    e.preventDefault();
    const removed = no.dataset.side === "old" ? T("diff.oldSide") : "";
    // The reference must be pasteable into a prompt unchanged, so the suffix
    // stays outside the @path:line form.
    post({ cmd: "copy", text: "@" + target + ":" + line + removed });
  });

  // A link inside a report must never navigate the app away. An external URL goes
  // to the OS browser, a relative link to another readable file opens as a tab,
  // and an in-page anchor (footnotes) scrolls. Without this, clicking a GitHub
  // link replaced the whole window with a web page.
  document.addEventListener("click", (e) => {
    const a = e.target.closest ? e.target.closest("a[href]") : null;
    if (!a) return;
    const href = a.getAttribute("href") || "";
    if (!href) return;
    e.preventDefault();

    if (href.startsWith("#")) {
      const id = decodeURIComponent(href.slice(1));
      const el = document.getElementById(id);
      if (el) {
        // A footnote is a place you leave and come back from, so it is a step too
        navRemember(activeTab, scrollRatio());
        el.scrollIntoView({ block: "center" });
      }
      return;
    }
    if (/^(https?|mailto):/i.test(href)) {
      post({ cmd: "open-external", url: href });
      return;
    }
    post({ cmd: "open-link", href });
  });

  /* ==================== block construction ==================== */

  // Rust sends content only and the frontend adds the shell, so positional metadata
  // like line numbers never pollutes the content hash: deleting a section leaves the rest alone.
  function makeBlock(html) {
    const el = document.createElement("div");
    el.className = "blk";
    el.innerHTML = String(html);
    el.querySelectorAll("[data-i18n-key]").forEach((n) => {
      n.textContent = T(n.dataset.i18nKey);
    });

    // A line number's tooltip is the reference itself, so it needs no words.
    el.querySelectorAll(".dno").forEach((n) => {
      const row = n.closest("tr");
      const file = row ? row.dataset.file : "";
      if (file) n.title = "@" + file + ":" + n.dataset.line;
      else if (n.classList.contains("plno") && docPath) {
        n.title = "@" + docPath + ":" + n.dataset.line;
      }
    });

    const failed = el.querySelector(".mdv-error");
    if (failed) failed.textContent = T("error.render");

    decorate(el);
    return el;
  }

  /* ==================== path:line references ==================== */

  // A report says "the retry lives in services/pay/retry.go:142". That is the one place
  // where reading turns into jumping, so it is a link: click it and the file opens here
  // with the line marked.
  const REF_RE = /@?[A-Za-z0-9_.\-\/\\]+\.[A-Za-z0-9]{1,8}:\d{1,6}(?:[-\u2013]\d{1,6})?/g;

  function linkifyRefs(root) {
    if (!root) return;
    // Code blocks are text to be read exactly as written, and links are already links
    const nodes = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const p = node.parentElement;
        if (!p || !node.nodeValue || node.nodeValue.length < 4) return NodeFilter.FILTER_REJECT;
        if (p.closest("pre, a, .ref, .mermaid, script, style")) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    while (walker.nextNode()) nodes.push(walker.currentNode);

    for (const node of nodes) {
      const text = node.nodeValue;
      const pieces = [];
      let last = 0;
      let found = false;
      REF_RE.lastIndex = 0;
      let m;
      while ((m = REF_RE.exec(text))) {
        const start = m.index;
        const before = start > 0 ? text[start - 1] : "";
        // Only whole references: not the tail of a URL, an identifier or a word
        if (before && /[\w@\/\\:.\-]/.test(before)) continue;
        if (/^[a-z]+:\/\//i.test(m[0])) continue;
        found = true;
        pieces.push(text.slice(last, start));
        const link = document.createElement("a");
        link.className = "ref";
        link.href = "#";
        const markup = m[0];
        const at = markup.lastIndexOf(":");
        const path = markup.slice(0, at).replace(/^@/, "");
        const range = markup.slice(at + 1).split(/[-\u2013]/);
        link.dataset.path = path;
        link.dataset.line = range[0];
        if (range[1]) link.dataset.end = range[1];
        link.textContent = markup;
        link.title = TF("ref.open", { path: path, line: range[0] });
        pieces.push(link);
        last = start + markup.length;
      }
      if (!found) continue;

      pieces.push(text.slice(last));
      const frag = document.createDocumentFragment();
      for (const piece of pieces) {
        frag.appendChild(typeof piece === "string" ? document.createTextNode(piece) : piece);
      }
      node.parentNode.replaceChild(frag, node);
    }
  }

  /* ==================== error marks on the scroller ==================== */

  // A 10MB log is skimmed by hunting for the red lines. The outline lists them; the
  // scrollbar shows where they are, which is the part that cannot be skimmed.
  let marks = []; // [{ratio, line, err}]

  function rebuildMarks() {
    marks = [];
    markIdx = -1;
    markScroll = -1;
    if (!rulerEl) return;

    // Only the log renderer tints rows, so only a log can have marks. A report or a
    // source file would pay for a full-document selector scan and a measurement pass
    // on every single patch to find out it has none.
    const logRows =
      document.body.classList.contains("plain-mode") &&
      !document.body.classList.contains("code-mode");
    if (!logRows) {
      if (!rulerEl.hidden) {
        rulerEl.hidden = true;
        rulerEl.replaceChildren();
      }
      return;
    }

    const bad = docEl.querySelectorAll(".pline.plog-err, .pline.plog-warn");
    const total = scroller.scrollHeight;
    if (!bad.length || !total) {
      rulerEl.hidden = true;
      rulerEl.replaceChildren();
      return;
    }

    const box = scroller.getBoundingClientRect();
    const base = box.top - scroller.scrollTop;
    bad.forEach((row) => {
      const no = row.querySelector(".plno");
      if (!no) return;
      const y = row.getBoundingClientRect().top - base;
      marks.push({
        ratio: Math.max(0, Math.min(1, y / total)),
        line: Number(no.dataset.line) || 0,
        err: row.classList.contains("plog-err"),
      });
    });

    rulerEl.hidden = false;
    rulerEl.style.top = box.top + "px";
    rulerEl.style.height = box.height + "px";
    paintMarks();
  }

  function paintMarks() {
    const h = rulerEl.clientHeight || scroller.clientHeight;
    const frag = document.createDocumentFragment();
    for (const m of marks) {
      const tick = document.createElement("div");
      tick.className = "tick " + (m.err ? "err" : "warn");
      tick.style.top = Math.round(m.ratio * h) + "px";
      tick.title = TF("ruler.mark", { n: m.line });
      tick.addEventListener("click", () => scrollToLine(m.line));
      frag.appendChild(tick);
    }
    rulerEl.replaceChildren(frag);
  }

  /**
   * F8 / Shift+F8: the next or previous marked line, wrapping around.
   *
   * The cursor is a position, not an index: jumping centres the target, so "the next
   * mark below the top edge" would find the same one again. It is re-derived from the
   * scroll position whenever the reader has scrolled away since the last jump.
   */
  let markIdx = -1;
  let markScroll = -1; // where the scroll was right after the last jump

  function stepMark(delta) {
    if (!marks.length) return;
    const moved = markIdx < 0 || Math.abs(scroller.scrollTop - markScroll) > 4;
    if (moved) {
      // Continue from what is on screen: the last mark whose line is above the top edge
      const here = (scroller.scrollTop + 8) / (scroller.scrollHeight || 1);
      markIdx = -1;
      for (let i = 0; i < marks.length; i++) {
        if (marks[i].ratio <= here) markIdx = i;
        else break;
      }
    }
    markIdx = (markIdx + delta + marks.length) % marks.length;
    const mark = marks[markIdx];
    scrollToLine(mark.line);
    markScroll = scroller.scrollTop;
    toast(TF("ruler.jump", { n: mark.line }));
  }

  /** Scroll to one line of the pane on screen and mark it. */
  function scrollToLine(line) {
    const no = document.querySelector('.plno[data-line="' + line + '"]');
    if (!no) return;
    const row = no.closest(".pline") || no.closest(".pblock") || no;
    setStick(false);
    row.scrollIntoView({ block: "center" });
    flash(row, 1);
  }

  /** Land on a line of the document on screen: a row in the panes, a block in a report. */
  function gotoLine(line, end) {
    const n = Number(line) || 0;

    if (document.body.classList.contains("plain-mode") || document.body.classList.contains("code-mode")) {
      const row = document.querySelector('.plno[data-line="' + n + '"]');
      if (!row) return;
      const block = row.closest(".pblock") || row;
      block.scrollIntoView({ block: "center" });
      flash(block, Math.max(1, Math.min(200, (Number(end) || n) - n + 1)));
      return;
    }

    // A Markdown report: find the block that line falls in
    if (!lineStarts.length || !n) return;
    let at = 0;
    for (let i = 0; i < lineStarts.length; i++) {
      const [start] = lineStarts[i];
      if (start <= n) at = i;
      else break;
    }
    gotoBlock(at);
    flash(els[at], Math.max(1, Math.min(200, (Number(end) || n) - n + 1)));
  }

  /** Mark what was just opened, so the eye finds it without hunting. */
  function flash(el, rows) {
    if (!el) return;
    el.classList.add("ref-target");
    const first = el.querySelector(".plno");
    if (first && rows > 1) {
      const start = Number(first.dataset.line) || 0;
      for (let i = 1; i < rows; i++) {
        const next = document.querySelector('.plno[data-line="' + (start + i) + '"]');
        if (next) (next.closest(".pblock") || next).classList.add("ref-target");
      }
    }
    setTimeout(() => {
      document.querySelectorAll(".ref-target").forEach((n) => n.classList.remove("ref-target"));
    }, 1800);
  }

  function decorate(el) {
    // Swap mermaid code blocks for a placeholder that shows the source until it renders
    el.querySelectorAll("pre > code.language-mermaid").forEach((code) => {
      const pre = code.parentElement;
      const box = document.createElement("div");
      box.className = "mermaid";
      box.dataset.src = code.textContent;
      box.textContent = code.textContent;
      pre.replaceWith(box);
    });

    el.querySelectorAll("table").forEach((t) => {
      const p = t.parentElement;
      if (p && p.classList.contains("table-wrap")) return;
      const box = document.createElement("div");
      box.className = "table-wrap";
      t.replaceWith(box);
      box.appendChild(t);
    });
    el.querySelectorAll("pre > code").forEach((c) => {
      const m = /(?:^|\s)language-([\w+#.-]+)/.exec(c.className || "");
      if (m) c.parentElement.dataset.lang = m[1];
    });
    linkifyRefs(el);

    decorateDiff(el);
    highlightBlocks(el);
    highlightDiffRows(el);
    decorateCopy(el);
    observeCode(el);
  }

  // A code block gets a copy button: an agent hands you a snippet to reuse far
  // more often than you want to select it by hand with the mouse.
  function decorateCopy(el) {
    el.querySelectorAll("pre").forEach((pre) => {
      if (pre.querySelector(".copy-code")) return;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "copy-code";
      btn.textContent = "⧉";
      btn.title = T("code.copy");
      btn.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        const code = pre.querySelector("code");
        post({ cmd: "copy", text: code ? code.textContent : pre.textContent });
      });
      pre.appendChild(btn);
    });
  }

  // Diffs get per-line roles instead of one flat slab of monospace: reading a diff
  // means scanning for additions and removals, and colour answers that far faster
  // than the leading +/- characters do.
  function decorateDiff(el) {
    el.querySelectorAll("pre > code.language-diff, pre > code.language-patch").forEach((code) => {
      const frag = document.createDocumentFragment();
      for (const line of code.textContent.split("\n")) {
        const span = document.createElement("span");
        span.className = "dl";
        if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("diff ")) {
          span.classList.add("dl-head");
        } else if (line.startsWith("@@")) {
          span.classList.add("dl-hunk");
        } else if (line.startsWith("+")) {
          span.classList.add("dl-add");
        } else if (line.startsWith("-")) {
          span.classList.add("dl-del");
        }
        span.textContent = line + "\n";
        frag.appendChild(span);
      }
      code.replaceChildren(frag);

      // Prose wants a narrow measure; a diff wants width. Let the diff break out.
      const blk = code.closest(".blk");
      if (blk) blk.classList.add("blk-diff");
    });
  }

  /* ==================== syntax highlighting ==================== */

  // highlight.js ships grammars under canonical names; people write aliases.
  const LANG_ALIAS = {
    js: "javascript", jsx: "javascript", mjs: "javascript", cjs: "javascript",
    ts: "typescript", tsx: "typescript",
    sh: "bash", shell: "bash", zsh: "bash", console: "bash",
    yml: "yaml",
    jsonc: "json", json5: "json",
    htm: "xml", html: "xml", svg: "xml",
    toml: "ini", cfg: "ini", conf: "ini",
    md: "markdown",
    ps: "powershell", pwsh: "powershell",
    rs: "rust", py: "python", rb: "ruby", "c++": "cpp",
    // Formats we deliberately leave flat: colouring them adds noise, not reading.
    text: "", txt: "", plain: "", plaintext: "", output: "", log: "", diff: "", patch: ""
  };

  function hljsLang(name) {
    const key = String(name || "").toLowerCase();
    const mapped = Object.prototype.hasOwnProperty.call(LANG_ALIAS, key) ? LANG_ALIAS[key] : key;
    if (!mapped || !window.hljs) return "";
    return window.hljs.getLanguage(mapped) ? mapped : "";
  }

  // Character ranges of the word-level marks, measured against the cell's text.
  // Highlighting rewrites the HTML, so the marks are collected first and
  // re-applied afterwards -- that is how syntax colours and word marks coexist.
  function markRanges(cell) {
    const marks = Array.from(cell.querySelectorAll(".dw"));
    if (!marks.length) return [];

    const order = new Map();
    const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
    let offset = 0;
    let node;
    while ((node = walker.nextNode())) {
      order.set(node, offset);
      offset += node.nodeValue.length;
    }

    const ranges = [];
    marks.forEach((m) => {
      const inner = document.createTreeWalker(m, NodeFilter.SHOW_TEXT);
      const first = inner.nextNode();
      if (!first) return;
      const start = order.get(first);
      const len = m.textContent.length;
      if (start === undefined || !len) return;
      ranges.push([start, start + len]);
    });
    return ranges.sort((a, b) => a[0] - b[0]);
  }

  /** Wrap [start, end) character ranges in .dw, splitting text nodes as needed. */
  function applyRanges(cell, ranges) {
    if (!ranges.length) return;

    const texts = [];
    const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walker.nextNode())) texts.push(node);

    let offset = 0;
    texts.forEach((t) => {
      const len = t.nodeValue.length;
      const from = offset;
      const to = offset + len;
      offset = to;

      const hits = ranges.filter(([s, e]) => e > from && s < to);
      if (!hits.length) return;

      const frag = document.createDocumentFragment();
      let cursor = 0;
      hits.forEach(([s, e]) => {
        const start = Math.max(0, s - from);
        const end = Math.min(len, e - from);
        if (start > cursor) {
          frag.appendChild(document.createTextNode(t.nodeValue.slice(cursor, start)));
        }
        const span = document.createElement("span");
        span.className = "dw";
        span.textContent = t.nodeValue.slice(start, end);
        frag.appendChild(span);
        cursor = end;
      });
      if (cursor < len) frag.appendChild(document.createTextNode(t.nodeValue.slice(cursor)));
      t.parentNode.replaceChild(frag, t);
    });
  }

  function highlightBlocks(el) {
    if (!window.hljs) return;
    el.querySelectorAll("pre > code").forEach((code) => {
      const name = code.parentElement.dataset.lang || "";
      // diff/patch lines are tinted by decorateDiff; mermaid has been replaced already
      if (/^(diff|patch|mermaid)$/i.test(name)) return;
      const lang = hljsLang(name);
      if (!lang) return;
      try {
        code.innerHTML = window.hljs.highlight(code.textContent, {
          language: lang,
          ignoreIllegals: true
        }).value;
        code.classList.add("hljs");
      } catch (e) {
        // leave it plain rather than half-coloured
      }
    });
  }

  function highlightDiffRows(el) {
    if (!window.hljs) return;
    el.querySelectorAll("table.dtable[data-lang]").forEach((table) => {
      const lang = hljsLang(table.dataset.lang);
      if (!lang) return;
      table.querySelectorAll("td.dc:not(.dmark)").forEach((cell) => {
        const text = cell.textContent;
        if (!text) return;
        const ranges = markRanges(cell);
        try {
          cell.innerHTML = window.hljs.highlight(text, {
            language: lang,
            ignoreIllegals: true
          }).value;
          applyRanges(cell, ranges);
        } catch (e) {
          // keep the plain text
        }
      });
    });
  }

  /* ==================== source files ==================== */

  // A source tab is one `.pblock` per 120 lines, each row holding its text in
  // `.ptext`. Colour is applied a block at a time and only when the block comes
  // near the viewport: a 100k-line generated file is 800 blocks, and colouring
  // all of them on open would freeze the window for seconds. It is the same trick
  // mermaid uses, so a file that is still being written only pays for the blocks
  // that actually arrived.
  let codeObserver = null;

  function codeObserverInit() {
    if (codeObserver) return codeObserver;
    codeObserver = new IntersectionObserver(
      (entries) => {
        const hit = entries.filter((e) => e.isIntersecting).map((e) => e.target);
        hit.forEach((n) => codeObserver.unobserve(n));
        hit.forEach(paintCode);
      },
      // Start a screen early, so the colour is there before the text is
      { root: scroller, rootMargin: "1000px" }
    );
    return codeObserver;
  }

  function observeCode(el) {
    const blocks = el.querySelectorAll(".pblock[data-lang]:not([data-hl])");
    if (!blocks.length) return;
    const obs = codeObserverInit();
    blocks.forEach((b) => {
      b.dataset.hl = "wait";
      obs.observe(b);
    });
  }

  function paintCode(block) {
    if (!block.isConnected || block.dataset.hl !== "wait") return;

    const lang = hljsLang(block.dataset.lang);
    const cells = block.querySelectorAll(".ptext");
    if (!window.hljs || !lang || !cells.length) { block.dataset.hl = "off"; return; }

    // Colour the block in one pass, then cut the markup back into rows. Colouring
    // line by line would be simpler, but it loses every construct that spans lines
    // (block comments, docstrings, template literals), which is most of the reason
    // to colour code at all.
    const code = Array.prototype.map.call(cells, (c) => c.textContent).join("\n");
    let rows = null;
    try {
      rows = splitHighlighted(
        window.hljs.highlight(code, { language: lang, ignoreIllegals: true }).value
      );
    } catch (e) {
      // A grammar that throws leaves the block readable, just flat
    }
    if (!rows || rows.length !== cells.length) { block.dataset.hl = "off"; return; }

    rows.forEach((html, i) => { cells[i].innerHTML = html; });
    block.dataset.hl = "done";
    // The text nodes were replaced, so any find range inside this block is stale
    if (findOpen) runFind(true);
  }

  /**
   * Split highlight.js output at newlines, reopening whatever span a break cut.
   *
   * Returns null when the markup is not the balanced spans highlight.js emits; the
   * caller then leaves the block flat instead of writing broken HTML.
   */
  function splitHighlighted(html) {
    const rows = [];
    const open = [];   // raw <span ...> tags still waiting for their </span>
    const token = /<span[^>]*>|<\/span>|\n/g;
    let row = "";
    let at = 0;
    let m;
    while ((m = token.exec(html))) {
      row += html.slice(at, m.index);
      at = token.lastIndex;
      if (m[0] === "\n") {
        rows.push(row + "</span>".repeat(open.length));
        row = open.join("");
      } else if (m[0] === "</span>") {
        if (!open.length) return null;
        open.pop();
        row += m[0];
      } else {
        open.push(m[0]);
        row += m[0];
      }
    }
    if (open.length) return null;
    rows.push(row + html.slice(at));
    return rows;
  }

  function applyTailDraft(flag) {
    els.forEach((el) => el.classList.remove("draft-tail"));
    if (flag && els.length) els[els.length - 1].classList.add("draft-tail");
  }

  // In-block update (list items): touch only the <li> elements that changed, so that
  // reading a long list while it grows leaves the other items and any selection alone.
  function applyInner(el, ops) {
    const box = el.firstElementChild;
    if (!box) return false;

    let cur = 0;
    for (const op of ops) {
      if (op.op === "keep") {
        cur += op.n;
      } else if (op.op === "del") {
        Array.prototype.slice.call(box.children, cur, cur + op.n)
          .forEach((k) => k.remove());
      } else if (op.op === "ins") {
        const ref = box.children[cur] || null;
        const tpl = document.createElement("template");
        tpl.innerHTML = op.items.join("");
        const frag = document.createDocumentFragment();
        Array.from(tpl.content.children).forEach((n) => {
          decorate(n);
          frag.appendChild(n);
        });
        box.insertBefore(frag, ref);
        cur += op.items.length;
      }
    }
    return true;
  }

  /* ==================== toast ==================== */

  function toast(msg) {
    toastEl.textContent = String(msg);
    toastEl.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toastEl.hidden = true; }, 1800);
  }

  /* ==================== scrolling and follow mode ==================== */

  const maxScroll = () => Math.max(1, scroller.scrollHeight - scroller.clientHeight);
  const scrollRatio = () => scroller.scrollTop / maxScroll();

  function atBottom() {
    return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <= FOLLOW_THRESHOLD;
  }

  function scrollToBottom() {
    ignoreScrollUntil = performance.now() + 200;
    scroller.scrollTop = scroller.scrollHeight;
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
    if (performance.now() >= ignoreScrollUntil) {
      if (atBottom()) {
        setStick(true);
      } else if (performance.now() - lastInput < 600) {
        // Only real user input ends follow mode; the browser's own scroll compensation does not count
        setStick(false);
      }
    }
    scheduleOutlineSync();
  }, { passive: true });

  window.addEventListener("wheel", markInput, { passive: true });
  scroller.addEventListener("mousedown", markInput, { passive: true });
  jumpEl.addEventListener("click", () => { setStick(true); scrollToBottom(); });

  /* ==================== scroll anchoring ==================== */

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
      ignoreScrollUntil = performance.now() + 200;
      scroller.scrollTop += delta;
    }
  }

  /* ==================== back / forward ==================== */

  // A position is a tab *plus* where you were in it, not just a tab: the outline
  // jumps within one document, and coming back has to land on the passage you
  // left rather than at the top of the same file.
  const navBack = [];
  const navFwd = [];
  const NAV_LIMIT = 100;
  let navTarget = null;  // ratio the next open() must restore instead of the tab's own
  let navQuiet = false;  // the pending activation is ours, so it is not a new entry

  function navRemember(id, ratio) {
    const last = navBack[navBack.length - 1];
    // Repeating the same place must not fill the stack with no-op steps
    if (last && last.id === id && Math.abs(last.ratio - ratio) < 0.002) return;
    navBack.push({ id, ratio });
    if (navBack.length > NAV_LIMIT) navBack.shift();
    navFwd.length = 0;
  }

  function navStep(back) {
    const from = back ? navBack : navFwd;
    const to = back ? navFwd : navBack;

    while (from.length) {
      const entry = from.pop();
      // A tab closed since then cannot be navigated to. Drop it and keep walking,
      // so Alt+Left still works after the target went away.
      if (entry.id !== activeTab && !tabs.some((t) => t.id === entry.id)) continue;

      to.push({ id: activeTab, ratio: scrollRatio() });
      if (to.length > NAV_LIMIT) to.shift();

      if (entry.id === activeTab) {
        setStick(false);
        ignoreScrollUntil = performance.now() + 220;
        scroller.scrollTop = entry.ratio * maxScroll();
        updateProgress();
        scheduleOutlineSync();
      } else {
        navTarget = entry.ratio;
        navQuiet = true;
        post({ cmd: "activate", id: entry.id });
      }
      return;
    }
  }

  /* ==================== tab strip ==================== */

  function renderTabs() {
    const frag = document.createDocumentFragment();

    for (const t of tabs) {
      const el = document.createElement("div");
      el.className = "tab" + (t.id === activeTab ? " active" : "");
      el.dataset.id = t.id;
      el.title = t.path;

      const title = document.createElement("span");
      title.className = "t-title";
      title.textContent = t.title || basename(t.path);
      el.appendChild(title);

      if (t.streaming) {
        const dot = document.createElement("span");
        dot.className = "t-dot";
        dot.title = T("tab.streaming");
        el.appendChild(dot);
      }

      const close = document.createElement("button");
      close.className = "t-close";
      close.textContent = "×";
      close.title = T("tab.close");
      close.addEventListener("click", (e) => {
        e.stopPropagation();
        post({ cmd: "close", id: t.id });
      });
      el.appendChild(close);

      el.addEventListener("click", () => {
        if (t.id !== activeTab) post({ cmd: "activate", id: t.id });
      });
      el.addEventListener("auxclick", (e) => {
        if (e.button === 1) post({ cmd: "close", id: t.id });
      });
      // The right-click menu is where VS Code keeps these two, and keeping the same
      // gesture is the whole reason there is no toolbar button for them.
      el.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        openTabMenu(e.clientX, e.clientY, t.id);
      });

      frag.appendChild(el);
    }

    tabstrip.replaceChildren(frag);
    const act = tabstrip.querySelector(".tab.active");
    if (act) act.scrollIntoView({ block: "nearest", inline: "nearest" });
  }

  function onTabs(list, activeId) {
    // Record the current tab's position before switching away
    if (els.length && els[0].isConnected) tabScroll.set(activeTab, scrollRatio());
    const next = activeId || 0;
    // Every user-driven switch lands here: a tab click, Ctrl+Tab, quick open, a link.
    // One rule instead of a call at each of those sites.
    if (!navQuiet && next !== activeTab) navRemember(activeTab, scrollRatio());
    navQuiet = false;
    tabs = list || [];
    activeTab = next;
    renderTabs();
  }

  /* ==================== tab context menu ==================== */

  // Right-clicking a tab offers what a reader needs to hand the file to someone else,
  // in the order VS Code lists it: the absolute path, the path relative to the tree
  // being read, and the folder in the file manager. All three act on the tab that was
  // right-clicked rather than on the active one, because copying the path of a file
  // you are not reading is the normal reason to open this menu.
  const TAB_MENU = [
    { key: "tab.menu.copyPath", cmd: "copy-path" },
    { key: "tab.menu.copyRelative", cmd: "copy-relative" },
    { key: "tab.menu.reveal", cmd: "reveal" }
  ];

  let tabMenu = null; // { el, rows: [div], cmds: [command], tabId, sel }

  function openTabMenu(x, y, tabId) {
    closeTabMenu();

    const el = document.createElement("div");
    el.id = "tabmenu";
    const rows = [];
    const cmds = [];
    TAB_MENU.forEach((spec) => {
      const row = document.createElement("div");
      row.className = "mi";
      row.textContent = T(spec.key);
      row.addEventListener("mouseenter", () => selectTabMenu(rows.indexOf(row)));
      row.addEventListener("click", () => runTabMenu(rows.indexOf(row)));
      el.appendChild(row);
      rows.push(row);
      cmds.push(spec.cmd);
    });

    document.body.appendChild(el);
    // A tab at the right or bottom edge must not push the menu off the window
    const box = el.getBoundingClientRect();
    el.style.left = Math.max(4, Math.min(x, window.innerWidth - box.width - 6)) + "px";
    el.style.top = Math.max(4, Math.min(y, window.innerHeight - box.height - 6)) + "px";

    tabMenu = { el, rows, cmds, tabId, sel: 0 };
    selectTabMenu(0);

    document.addEventListener("mousedown", tabMenuOutside, true);
    document.addEventListener("keydown", tabMenuKey, true);
    window.addEventListener("scroll", closeTabMenu, true);
    window.addEventListener("blur", closeTabMenu);
  }

  function closeTabMenu() {
    if (!tabMenu) return;
    tabMenu.el.remove();
    tabMenu = null;
    document.removeEventListener("mousedown", tabMenuOutside, true);
    document.removeEventListener("keydown", tabMenuKey, true);
    window.removeEventListener("scroll", closeTabMenu, true);
    window.removeEventListener("blur", closeTabMenu);
  }

  function selectTabMenu(i) {
    if (!tabMenu) return;
    const n = tabMenu.rows.length;
    tabMenu.sel = (i + n) % n;
    tabMenu.rows.forEach((row, j) => row.classList.toggle("sel", j === tabMenu.sel));
  }

  function runTabMenu(i) {
    if (!tabMenu) return;
    const cmd = tabMenu.cmds[i];
    const id = tabMenu.tabId;
    closeTabMenu();
    if (cmd) post({ cmd, id });
  }

  function tabMenuOutside(e) {
    if (tabMenu && !tabMenu.el.contains(e.target)) closeTabMenu();
  }

  // Same keys VS Code's menu takes: arrows move, Enter runs, Escape leaves. Any other
  // key closes the menu and is then left to the page, so typing still scrolls.
  function tabMenuKey(e) {
    if (!tabMenu) return;
    if (e.key === "Escape") closeTabMenu();
    else if (e.key === "ArrowDown") selectTabMenu(tabMenu.sel + 1);
    else if (e.key === "ArrowUp") selectTabMenu(tabMenu.sel - 1);
    else if (e.key === "Enter") runTabMenu(tabMenu.sel);
    else {
      closeTabMenu();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  }

  /* ==================== file tree ==================== */

  // The sidebar is a file tree, one directory at a time: Rust lists a folder when it
  // is expanded, so a repository is browsable to any depth without paying for a deep
  // scan at startup. Expansion and the rows themselves live here, which is also why a
  // refresh only has to ask for the folders this side has already opened.
  const treeDirs = new Map(); // rel -> { loaded, expanded, nodes }
  let treeCurrent = "";       // rel of the open document, for the highlight
  let treeSel = "";           // keyboard cursor: the row the arrow keys act on
  let treeRowList = [];       // the rows on screen, in order, for those keys

  function treeDir(rel) {
    let dir = treeDirs.get(rel);
    if (!dir) {
      dir = { loaded: false, expanded: false, nodes: [] };
      treeDirs.set(rel, dir);
    }
    return dir;
  }

  /** One folder's children, fresh from Rust. */
  function renderTreeChildren(rel, nodes) {
    const dir = treeDir(rel);
    dir.nodes = nodes || [];
    dir.loaded = true;
    renderTree();
  }

  function renderTree() {
    const frag = document.createDocumentFragment();
    const root = treeDirs.get("");
    treeRowList = [];

    if (!root || !root.loaded) return;
    if (!root.nodes.length) {
      const empty = document.createElement("div");
      empty.className = "empty";
      empty.textContent = T("tree.empty");
      frag.appendChild(empty);
    } else {
      treeRows(frag, "", 0);
    }
    treeEl.replaceChildren(frag);
  }

  // Rows are rebuilt rather than patched: a folder holds a handful of entries, and the
  // expansion state lives in `treeDirs`, so a rebuild costs nothing visible. The same
  // walk records the rows on screen, which is what the arrow keys step through.
  function treeRows(parent, rel, depth) {
    const dir = treeDirs.get(rel);
    if (!dir) return;

    for (const node of dir.nodes) {
      // A folder's own state, needed before the row is drawn: the caret and whether
      // its children follow
      const child = node.dir ? treeDirs.get(node.rel) : null;
      const expanded = !!(child && child.expanded);

      const row = document.createElement("div");
      row.className =
        "t-row" +
        (node.dir ? " dir" : "") +
        (node.unread ? " unread" : "") +
        (node.rel === treeCurrent ? " current" : "") +
        (node.rel === treeSel ? " sel" : "");
      // Indentation belongs to the row, so the hover stripe covers the full width
      row.style.paddingLeft = 6 + depth * 13 + "px";
      if (node.path) row.title = node.path;
      treeRowList.push({ rel: node.rel, dir: node.dir, expanded, parent: rel });

      const caret = document.createElement("span");
      caret.className = "t-caret";
      if (node.dir) caret.textContent = expanded ? "▾" : "▸";
      row.appendChild(caret);

      const name = document.createElement("span");
      name.className = "t-name";
      name.textContent = node.name;
      row.appendChild(name);

      if (node.unread) {
        const dot = document.createElement("span");
        dot.className = "t-dot";
        dot.title = T("tree.unread");
        row.appendChild(dot);
      }

      row.addEventListener("click", () => {
        treeSel = node.rel;
        if (node.dir) toggleTreeDir(node.rel);
        else post({ cmd: "open", path: node.path });
      });

      parent.appendChild(row);
      if (expanded) treeRows(parent, node.rel, depth + 1);
    }
  }


  /** Move the keyboard cursor to a row, keeping it on screen. */
  function treeFocusRow(rel) {
    treeSel = rel;
    renderTree();
    const at = treeRowList.findIndex((r) => r.rel === rel);
    if (at >= 0) {
      const row = treeEl.querySelectorAll(".t-row")[at];
      if (row) row.scrollIntoView({ block: "nearest" });
    }
  }

  /** Put the keyboard into the tree, starting from the open document. */
  function treeFocus() {
    // Ctrl+Shift+E is meant to put the keyboard *in the file list*; with the sidebar
    // folded away the focus would go to something invisible.
    revealSide();
    if (!treeRowList.length) {
      treeFocusRow(treeCurrent || "");
      if (!treeRowList.length) return;
    }
    const start = treeRowList.some((r) => r.rel === treeSel)
      ? treeSel
      : treeRowList.some((r) => r.rel === treeCurrent)
        ? treeCurrent
        : treeRowList[0].rel;
    treeFocusRow(start);
    treeEl.focus();
  }

  // Arrow keys walk the rows, left and right fold and unfold, Enter opens -- the same
  // keys the file list has in VS Code, minus the ones that mean nothing for a reader
  treeEl.addEventListener("keydown", (e) => {
    const at = treeRowList.findIndex((r) => r.rel === treeSel);
    const here = at >= 0 ? treeRowList[at] : null;

    switch (e.key) {
      case "ArrowDown":
        if (at + 1 < treeRowList.length) treeFocusRow(treeRowList[at + 1].rel);
        break;
      case "ArrowUp":
        if (at > 0) treeFocusRow(treeRowList[at - 1].rel);
        else if (at < 0 && treeRowList.length) treeFocusRow(treeRowList[0].rel);
        break;
      case "Home":
        if (treeRowList.length) treeFocusRow(treeRowList[0].rel);
        break;
      case "End":
        if (treeRowList.length) treeFocusRow(treeRowList[treeRowList.length - 1].rel);
        break;
      case "ArrowRight":
        if (!here) break;
        if (here.dir && !here.expanded) {
          toggleTreeDir(here.rel);
          treeFocusRow(here.rel);
        } else if (here.dir) {
          const next = treeRowList[at + 1];
          if (next && next.parent === here.rel) treeFocusRow(next.rel);
        }
        break;
      case "ArrowLeft":
        if (!here) break;
        if (here.dir && here.expanded) {
          toggleTreeDir(here.rel);
          treeFocusRow(here.rel);
        } else if (here.parent && here.parent !== here.rel) {
          treeFocusRow(here.parent);
        }
        break;
      case "Enter":
      case " ":
        if (!here) break;
        if (here.dir) {
          toggleTreeDir(here.rel);
          treeFocusRow(here.rel);
        } else {
          const node = findTreeNode(here.rel);
          if (node && node.path) post({ cmd: "open", path: node.path });
        }
        break;
      case "Escape":
        // Hand the keyboard back to the document, where j/k and Ctrl+F live
        treeSel = "";
        renderTree();
        scroller.focus();
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  });

  function findTreeNode(rel) {
    for (const dir of treeDirs.values()) {
      for (const node of dir.nodes) if (node.rel === rel) return node;
    }
    return null;
  }

  function toggleTreeDir(rel) {
    const dir = treeDir(rel);
    dir.expanded = !dir.expanded;
    if (dir.expanded && !dir.loaded) post({ cmd: "children", rel });
    renderTree();
  }

  /**
   * Rust saw something change on disk: ask again for the folders already listed.
   *
   * Coalesced, because a streaming report pushes "something changed" with every patch
   * and each answer rebuilds the whole tree: without this, a tree with a dozen open
   * folders relists all of them several times a second while a report is being written.
   */
  let treeStaleTimer = 0;
  function treeStale() {
    clearTimeout(treeStaleTimer);
    treeStaleTimer = setTimeout(() => {
      treeStaleTimer = 0;
      for (const [rel, dir] of treeDirs) {
        if (dir.loaded) post({ cmd: "children", rel });
      }
    }, 120);
  }

  /** The document on screen moved: move the highlight and clear its unread dot. */
  function treeSelect(rel) {
    treeCurrent = rel || "";
    revealTreePath(treeCurrent);
    for (const dir of treeDirs.values()) {
      for (const node of dir.nodes) {
        if (node.rel === treeCurrent) node.unread = false;
      }
    }
    renderTree();
  }

  /**
   * Expand the folders above the document on screen, so its highlighted row is
   * actually visible.
   *
   * A report opened from quick open, from the command line or from a `path:line`
   * reference can sit under folders nobody expanded yet, and a highlight you cannot
   * see is not a highlight. Only ever expands -- folding a folder is the reader's
   * decision -- and only walks folders the tree is already showing, so a path outside
   * the root, or a repository view whose "path" is a label, expands nothing.
   */
  function revealTreePath(rel) {
    if (!rel || rel === ".") return;
    const parts = rel.split("/");
    if (parts.length < 2) return;

    const root = treeDirs.get("");
    if (!root || !root.loaded) return;

    let parent = "";
    for (let i = 0; i < parts.length - 1; i++) {
      const name = parts[i];
      const from = treeDirs.get(parent);
      if (!from || !from.loaded) return;
      if (!from.nodes.some((n) => n.dir && n.name === name)) return;

      parent = parent ? parent + "/" + name : name;
      const dir = treeDir(parent);
      if (!dir.expanded) dir.expanded = true;
      // Asking for a folder that already has its rows would only cost a relist
      if (!dir.loaded) post({ cmd: "children", rel: parent });
    }
  }
  /* ==================== outline ==================== */

  function renderOutline(list) {
    outline = list || [];
    const frag = document.createDocumentFragment();

    // In diff mode an empty outline means "no changes", which the article already
    // says; "this report has no headings" would be the wrong word for it.
    if (!outline.length && !document.body.classList.contains("diff-mode")) {
      const empty = document.createElement("div");
      empty.className = "empty";
      empty.textContent = T("outline.empty");
      frag.appendChild(empty);
    }

    outline.forEach((item) => {
      const el = document.createElement("div");
      el.className = "o lv" + Math.min(6, Math.max(1, item.level));
      el.textContent = item.text;
      el.title = item.text + "  " + TF("outline.lineTip", { n: item.line });
      el.addEventListener("click", () => gotoBlock(item.block));
      frag.appendChild(el);
    });

    outlineEl.replaceChildren(frag);
    outlineEl.scrollTop = 0;
    // The rows are new, so the highlight has to be applied to them again
    outlineActive = -1;
  }

  function gotoBlock(index) {
    const el = els[index];
    if (!el) return;
    markInput();
    navRemember(activeTab, scrollRatio());
    setStick(false);
    const top = el.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    ignoreScrollUntil = performance.now() + 220;
    // The pinned bar sits over the text; land the heading under it, not behind it
    const pinned = pinEl && !pinEl.hidden ? pinEl.offsetHeight : 0;
    scroller.scrollTop = Math.max(0, top - 46 - pinned);
    syncOutlineActive();
  }

  let outlineRaf = 0;
  /// Which outline row is currently highlighted, so the pane is only scrolled when it moves
  let outlineActive = -1;
  function scheduleOutlineSync() {
    if (outlineRaf) return;
    outlineRaf = requestAnimationFrame(() => {
      outlineRaf = 0;
      syncOutlineActive();
    });
  }

  function syncOutlineActive() {
    const nodes = outlineEl.children;
    if (!outline.length || nodes.length === 0) {
      paintPinbar(null, null);
      return;
    }

    // Compare each heading block's own position with the top of the content viewport,
    // instead of computing a visible-block index, which the breadcrumb and content-visibility distort.
    // The 76px lift lets a heading sitting right at the top count as current, not the previous section.
    const base = scroller.getBoundingClientRect().top + 76;
    let best = 0;
    for (let i = 0; i < outline.length; i++) {
      const el = els[outline[i].block];
      if (!el) continue;
      if (el.getBoundingClientRect().top <= base) best = i;
      else break;
    }

    for (let i = 0; i < nodes.length; i++) {
      nodes[i].classList.toggle("active", i === best);
    }
    // Scrolling the outline is a layout write; doing it on every frame fights the
    // reader's own scrolling of the pane for a position that has not moved.
    if (best !== outlineActive) {
      outlineActive = best;
      const act = nodes[best];
      if (act && act.scrollIntoView) act.scrollIntoView({ block: "nearest" });
    }

    // The pinned bar follows the same reading line: the current heading only pins once
    // it has scrolled under it
    const current = els[outline[best].block];
    const passed = current && current.getBoundingClientRect().top <= base;
    paintPinbar(passed ? best : null, base);
    measureCrumb();
  }

  /* ==================== pinned heading ==================== */

  // Where the crumb ends is where the pinned bar starts; measured rather than assumed,
  // because the crumb grows when the path wraps. The write is skipped while the height
  // is unchanged: this runs on every scroll frame, and rewriting a custom property
  // invalidates style for the whole article.
  let crumbHeight = -1;
  /// The heading chain the pinned bar currently shows, so an unchanged chain is not redrawn
  let pinSignature = "";
  function measureCrumb() {
    const crumb = document.getElementById("crumb");
    if (!crumb) return;
    const height = crumb.offsetHeight;
    if (height === crumbHeight) return;
    crumbHeight = height;
    scroller.style.setProperty("--crumb-h", height + "px");
  }

  /** Pin the current heading and its ancestors over the text, like VS Code's sticky scroll. */
  function paintPinbar(best, base) {
    if (!pinEl) return;
    // Only a Markdown document has headings to pin. A log, a source file and a diff are
    // addressed by line, and their outline entries are one line each -- pinning "the
    // line above" there would be noise, not orientation.
    const pinnable =
      !document.body.classList.contains("edit-mode") &&
      !document.body.classList.contains("plain-mode") &&
      !document.body.classList.contains("code-mode") &&
      !document.body.classList.contains("diff-mode");
    if (best === null || best === undefined || !pinnable) {
      pinSignature = "";
      if (!pinEl.hidden) {
        pinEl.hidden = true;
        pinEl.replaceChildren();
      }
      return;
    }

    // Walk back from the current heading collecting each level's parent
    const chain = [];
    let level = 99;
    for (let i = best; i >= 0; i--) {
      const item = outline[i];
      if (!item) break;
      if (item.level < level) {
        chain.unshift(item);
        level = item.level;
      }
      if (level <= 1) break;
    }

    // The bar is redrawn only when the chain actually changed. Rebuilding it on every
    // frame would throw away and recreate the same buttons 60 times a second while
    // the reader scrolls through one section.
    const signature = chain.map((item) => item.block).join(",");
    if (!pinEl.hidden && signature === pinSignature) return;
    pinSignature = signature;

    pinEl.hidden = false;
    const frag = document.createDocumentFragment();
    chain.forEach((item, i) => {
      if (i > 0) {
        const sep = document.createElement("span");
        sep.className = "sep";
        sep.textContent = "›";
        frag.appendChild(sep);
      }
      const seg = document.createElement("button");
      seg.className = "seg";
      seg.textContent = item.text;
      seg.title = TF("outline.lineTip", { n: item.line });
      seg.addEventListener("click", () => gotoBlock(item.block));
      frag.appendChild(seg);
    });
    pinEl.replaceChildren(frag);
  }

  /* ==================== mermaid ==================== */

  let mermaidRequested = false;
  let mermaidObserver = null;
  const pendingMermaid = [];

  function mermaidObserverInit() {
    if (mermaidObserver) return mermaidObserver;
    mermaidObserver = new IntersectionObserver(
      (entries) => {
        const hit = entries.filter((e) => e.isIntersecting).map((e) => e.target);
        hit.forEach((n) => mermaidObserver.unobserve(n));
        if (hit.length) queueMermaid(hit);
      },
      // Start rendering 800px early, so it is already drawn when you scroll to it
      { root: scroller, rootMargin: "800px" }
    );
    return mermaidObserver;
  }

  // Only watch diagrams near the viewport: far blocks have no layout, so mermaid measures zero
  function observeMermaid() {
    const nodes = docEl.querySelectorAll(".mermaid:not([data-done])");
    if (!nodes.length) return;
    const obs = mermaidObserverInit();
    nodes.forEach((n) => obs.observe(n));
  }

  function queueMermaid(nodes) {
    if (!window.mermaid) {
      pendingMermaid.push(...nodes);
      requestMermaid();
      return;
    }
    runMermaid(nodes);
  }

  async function runMermaid(nodes) {
    const fresh = nodes.filter((n) => n.isConnected && !n.dataset.done);
    if (!fresh.length) return;
    fresh.forEach((n) => { n.dataset.done = "1"; });
    try {
      await window.mermaid.run({ nodes: fresh, suppressErrors: true });
    } catch (e) {
      console.error("mermaid render failed", e);
      fresh.forEach(fallbackMermaid);
      return;
    }
    // A mermaid syntax error does not throw; it draws its own error graphic instead.
    // For a reader the source is far more useful, so swap it back in.
    fresh.forEach((n) => {
      if (n.querySelector('[aria-roledescription="error"], .error-icon, .error-text')) {
        fallbackMermaid(n);
      } else {
        n.classList.add("mermaid-done");
      }
    });
  }

  // On failure show the source honestly; never leave a blank box
  function fallbackMermaid(n) {
    const src = n.dataset.src || n.textContent || "";
    const pre = document.createElement("pre");
    pre.className = "mermaid-failed";
    pre.dataset.lang = "mermaid";
    const code = document.createElement("code");
    code.textContent = src;
    pre.appendChild(code);
    n.replaceChildren(pre);
  }

  function requestMermaid() {
    if (mermaidRequested) return;
    mermaidRequested = true;
    post({ cmd: "need-mermaid" });
  }

  /* ==================== zoom ==================== */

  // Rust owns the scale (it is the process that can set it) and remembers it; this side
  // owns the keys and the feedback. 10% per press, 80..200 like a font-size picker.
  const ZOOM_MIN = 80;
  const ZOOM_MAX = 200;
  const ZOOM_STEP = 10;
  let zoomLevel = 100;

  function setZoom(level) {
    const next = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(level / ZOOM_STEP) * ZOOM_STEP));
    if (next === zoomLevel) return;
    zoomLevel = next;
    post({ cmd: "zoom", level: next });
    toast(TF("toast.zoom", { n: next }));
  }
  /* ==================== word wrap ==================== */

  // Code in a report keeps the columns its author typed unless this is on: a wrapped
  // line is easier to read, a fixed one is easier to trust.
  let wrapOn = false;

  function applyWrap(on) {
    wrapOn = !!on;
    document.body.classList.toggle("wrap-on", wrapOn);
    if (btnWrap) btnWrap.classList.toggle("on", wrapOn);
    btnWrap.title = T(wrapOn ? "wrap.on" : "wrap.off") + " (Alt+Z)";
  }

  function toggleWrap() {
    applyWrap(!wrapOn);
    post({ cmd: "wrap", on: wrapOn });
    toast(T(wrapOn ? "toast.wrapOn" : "toast.wrapOff"));
  }
  /* ==================== draft pad ==================== */

  // The one place mdv writes. It exists for "draft a long message and send it", not
  // for editing code or logs, so it is deliberately the least editor that can do that
  // job: raw Markdown in a textarea, autosave, and the rendered view back when done.
  let editingTab = 0;   // tab id in the draft pad, 0 = none
  let editDirty = false;
  let editTimer = 0;
  const EDIT_AUTOSAVE = 1200; // ms after the last keystroke

  function setDirty(on) {
    editDirty = on;
    dirtyEl.hidden = !on;
  }

  function paintEditLabels() {
    const editing = !!editingTab;
    const label = btnEdit.querySelector("span");
    if (label) label.textContent = T(editing ? "edit.done" : "edit.toggle");
    btnEdit.title = T(editing ? "edit.doneTitle" : "edit.toggleTitle");
  }

  function startEdit(text) {
    if (!activeTab) return;
    editingTab = activeTab;
    editorEl.value = text;
    editorEl.hidden = false;
    document.body.classList.add("edit-mode");
    setDirty(false);
    paintEditLabels();
    // Caret at the end: a fresh draft is empty, a reopened one continues where it stopped
    editorEl.focus();
    editorEl.setSelectionRange(text.length, text.length);
  }

  function saveEdit() {
    if (!editingTab) return;
    clearTimeout(editTimer);
    setDirty(false);
    post({ cmd: "save", id: editingTab, text: editorEl.value });
  }

  /**
   * Leave the draft pad. `resync` re-renders what was just written, which is what the
   * reader wants when they stay on the tab; switching tabs does not need it, because
   * the next activation pushes the document anyway.
   */
  function finishEdit(resync) {
    if (!editingTab) return;
    if (editDirty) saveEdit();
    editingTab = 0;
    editorEl.hidden = true;
    document.body.classList.remove("edit-mode");
    paintEditLabels();
    if (resync) post({ cmd: "resync" });
  }

  function toggleEdit() {
    if (editingTab) { finishEdit(true); return; }
    if (!docPath || btnEdit.hidden) return;
    post({ cmd: "edit" }); // Rust sends the raw Markdown back as `editText`
  }

  editorEl.addEventListener("input", () => {
    if (!editingTab) return;
    setDirty(true);
    // Losing a paragraph because the window was closed is not a trade worth making for
    // a save button nobody remembers to press
    clearTimeout(editTimer);
    editTimer = setTimeout(saveEdit, EDIT_AUTOSAVE);
  });

  // The global handler ignores INPUT and TEXTAREA, so the keys the pad needs are
  // handled here, next to the writing -- including the two that leave it
  editorEl.addEventListener("keydown", (e) => {
    if (e.isComposing) return;

    if ((e.ctrlKey || e.metaKey) && (e.key === "s" || e.key === "S")) {
      e.preventDefault();
      saveEdit();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && (e.key === "e" || e.key === "E")) {
      e.preventDefault();
      toggleEdit();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && (e.key === "n" || e.key === "N")) {
      e.preventDefault();
      openNewName();
      return;
    }
    if (e.key === "Tab") {
      // Tab indents the draft instead of leaving it: markdown lists need it
      e.preventDefault();
      const at = editorEl.selectionStart;
      editorEl.setRangeText("  ", at, editorEl.selectionEnd, "end");
      setDirty(true);
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      finishEdit(true);
    }
  });

  btnEdit.addEventListener("click", toggleEdit);

  // One listener for every reference in the document: blocks come and go with each
  // patch, and rewiring them one by one would not survive it.
  docEl.addEventListener("click", (e) => {
    const link = e.target && e.target.closest ? e.target.closest("a.ref") : null;
    if (!link) return;
    e.preventDefault();
    post({
      cmd: "open-ref",
      path: link.dataset.path,
      line: Number(link.dataset.line) || 0,
      end: Number(link.dataset.end) || 0,
    });
  });

  /* ---------- new file ---------- */

  function openNewName() {
    // The box lives in the sidebar, so asking for a new file with the sidebar
    // collapsed would put the cursor somewhere nobody can see.
    revealSide();
    newNameEl.hidden = false;
    newNameEl.value = "";
    newNameEl.focus();
  }

  function closeNewName() {
    newNameEl.hidden = true;
    newNameEl.value = "";
  }

  btnNew.addEventListener("click", openNewName);
  btnWrap.addEventListener("click", toggleWrap);

  newNameEl.addEventListener("keydown", (e) => {
    if (e.isComposing) return;

    if (e.key === "Enter") {
      e.preventDefault();
      const name = newNameEl.value.trim();
      closeNewName();
      if (name) post({ cmd: "new-file", name });
    } else if (e.key === "Escape") {
      e.preventDefault();
      closeNewName();
    }
  });

  /* ==================== rendering ==================== */

  function open(msg) {
    // Leaving a draft: write it before the next document takes the screen. No resync --
    // the tab being left is no longer the active one, and the sidecar reloads it anyway.
    if (editingTab && editingTab !== msg.tabId) finishEdit(false);

    docPath = msg.path || "";
    // Diff mode has no tabs; the sidebar becomes pure hunk outline.
    document.body.classList.toggle("diff-mode", !!msg.diff);
    // A log and a source file share the line layout; a source file has no outline
    // to show, so the pane is hidden rather than left as an empty column.
    document.body.classList.toggle("plain-mode", !!msg.plain);
    document.body.classList.toggle("code-mode", !!msg.code);
    activeTab = msg.tabId || activeTab;
    relpathEl.textContent = msg.relPath || docPath;
    relpathEl.title = docPath;
    document.title = (msg.title || "mdv") + " — mdv";
    lineStarts = Array.isArray(msg.lineStarts) ? msg.lineStarts : [];
    treeSelect(msg.relPath); // keep the tree's highlight and unread dot in step

    // Only a Markdown document has a draft pad: a log, a source file or a diff is
    // something this window reads, not something it rewrites
    const editable = !(msg.plain || msg.code || msg.diff);
    btnEdit.hidden = !editable;
    if (!editable && editingTab === activeTab) finishEdit(false);

    const frag = document.createDocumentFragment();
    els = (msg.blocks || []).map((html) => {
      const el = makeBlock(html);
      frag.appendChild(el);
      return el;
    });
    docEl.replaceChildren(frag);

    revEl.textContent = "rev " + (msg.rev || 0);
    renderOutline(msg.outline);
    applyTailDraft(msg.tailDraft);
    observeMermaid();

    // Restore order: where history sends us > this tab's remembered position >
    // follow the tail if still writing > top.
    //
    // The update counter belongs to the document that was on screen a moment ago, so
    // it is reset here rather than per branch: an "N updates" pill carried over from
    // another tab counts something the reader never saw arrive.
    pending = 0;
    jumpEl.hidden = true;
    const navRatio = navTarget;
    navTarget = null;
    const saved = navRatio !== null ? navRatio : tabScroll.get(activeTab);
    if (saved !== undefined) {
      setStick(false);
      if (navRatio !== null) {
        // Landing here by history makes this the tab's remembered position too, and
        // the restored scroll must not be mistaken for the user scrolling to the tail.
        tabScroll.set(activeTab, navRatio);
        ignoreScrollUntil = performance.now() + 220;
      }
      scroller.scrollTop = saved * maxScroll();
    } else if (msg.tailDraft) {
      setStick(true);
      scrollToBottom();
    } else {
      setStick(false);
      scroller.scrollTop = 0;
    }
    updateProgress();
    // Layout settles a frame or two after restoring (content-visibility), so sync the outline again
    requestAnimationFrame(() => requestAnimationFrame(syncOutlineActive));
    // The marks are measured from real row positions, so they want the settled layout too
    requestAnimationFrame(() => rebuildMarks());
  }

  function patch(msg) {
    // While the draft pad is on screen the textarea is the truth. Applying a patch
    // would fight the cursor, and the file is re-read when the pad closes.
    if (editingTab && editingTab === activeTab) {
      revEl.textContent = "rev " + (msg.rev || 0);
      return;
    }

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
      } else if (op.op === "inner") {
        const el = els[cursor];
        if (!el || !applyInner(el, op.ops)) {
          post({ cmd: "resync" });
          return;
        }
      }
    }

    if (msg.total !== undefined && els.length !== msg.total) {
      // The instruction stream and the DOM disagree: start over rather than continue wrongly
      console.warn("block count mismatch, requesting reload:", els.length, "!=", msg.total);
      post({ cmd: "resync" });
      return;
    }

    revEl.textContent = "rev " + (msg.rev || 0);
    applyTailDraft(msg.tailDraft);
    if (msg.outline) renderOutline(msg.outline);
    observeMermaid();

    if (stick) {
      scrollToBottom();
    } else {
      restoreAnchor(anchor);
      pending += 1;
      jumpN.textContent = String(pending);
      jumpEl.hidden = false;
    }
    updateProgress();
    scheduleOutlineSync();
    rebuildMarks();
  }

  function empty() {
    // No document: nothing to draft in, and nothing to write back
    clearTimeout(editTimer);
    editingTab = 0;
    editDirty = false;
    editorEl.value = "";
    editorEl.hidden = true;
    dirtyEl.hidden = true;
    btnEdit.hidden = true;
    document.body.classList.remove("edit-mode");
    if (pinEl) {
      pinEl.hidden = true;
      pinEl.replaceChildren();
    }
    if (rulerEl) {
      rulerEl.hidden = true;
      rulerEl.replaceChildren();
      marks = [];
      markIdx = -1;
      markScroll = -1;
    }

    // The document is gone, so everything that described it goes too: a path:line
    // reference or a quote computed against the previous file would name the wrong one.
    docPath = "";
    lineStarts = [];
    pending = 0;
    jumpEl.hidden = true;

    els = [];
    docEl.replaceChildren();
    renderOutline([]);
    relpathEl.textContent = "";
    revEl.textContent = "";
    posEl.textContent = "";
    treeSelect("");

    const hint = document.createElement("div");
    hint.className = "blk";
    hint.innerHTML =
      "<h1>" + T("empty.title") + "</h1>" +
      "<p>" + T("empty.hint") + "</p>" +
      "<p>" + T("empty.usage") + "</p>" +
      "<h2>" + T("empty.keys") + "</h2>" +
      "<ul>" +
      "<li>" + T("empty.keys1") + "</li>" +
      "<li>" + T("empty.keys2") + "</li>" +
      "<li>" + T("empty.keys3") + "</li>" +
      "</ul>";
    docEl.appendChild(hint);
    els = [hint];
  }

  /* ==================== quick open ==================== */

  let quickItems = [];
  let quickSel = 0;
  let quickTimer = 0;
  let composing = false; // do not filter while a CJK IME is composing
  let quickMode = "file"; // "file" (Ctrl+P) or "symbol" (Ctrl+Shift+O)

  function openQuick(mode) {
    quickMode = mode === "symbol" ? "symbol" : "file";
    quickEl.hidden = false;
    quickInput.value = "";
    quickInput.placeholder = T(
      quickMode === "symbol" ? "quick.symbolPlaceholder" : "quick.placeholder"
    );
    quickInput.focus();
    // Symbols are already in memory; only files need the catalog from Rust
    if (quickMode === "symbol") renderSymbols("");
    else post({ cmd: "quick", query: "" });
  }

  function closeQuick() {
    quickEl.hidden = true;
    quickInput.blur();
  }

  // A quick-open row paints the characters the fuzzy matcher matched, so a hit like
  // `csplain` -> `crates/core/src/plain.rs` explains itself instead of looking like a
  // typo. Positions come per field from Rust and index that field's characters.
  function markedText(text, positions) {
    const span = document.createElement("span");
    if (!positions || !positions.length) {
      span.textContent = text;
      return span;
    }

    const hits = new Set(positions);
    let piece = "";
    let marked = false;
    const flush = () => {
      if (!piece) return;
      if (marked) {
        const mark = document.createElement("mark");
        mark.textContent = piece;
        span.appendChild(mark);
      } else {
        span.appendChild(document.createTextNode(piece));
      }
      piece = "";
    };

    // Spread, not index: Rust counts characters, JS indexes UTF-16 units. `Array.from`
    // splits by code point, so a CJK or emoji name stays aligned.
    Array.from(text).forEach((ch, i) => {
      const on = hits.has(i);
      if (on !== marked) {
        flush();
        marked = on;
      }
      piece += ch;
    });
    flush();
    return span;
  }

  function renderQuick(items) {
    quickItems = items || [];
    paintQuick();
  }

  // Go to symbol: the outline is already the map, this turns it into a picker. Filtering
  // happens here rather than in Rust because the list is a few dozen headings that are
  // already on this side.
  function renderSymbols(query) {
    const q = query.trim().toLowerCase();
    const hits = [];
    for (const item of outline) {
      const text = item.text || "";
      const at = q ? text.toLowerCase().indexOf(q) : 0;
      if (q && at < 0) continue;
      hits.push({ item, at });
    }
    // A heading that starts with what you typed wins, then the shorter one
    hits.sort((a, b) => a.at - b.at || a.item.text.length - b.item.text.length);
    quickItems = hits.map((h) => ({
      symbol: true,
      name: h.item.text,
      level: h.item.level,
      line: h.item.line,
      block: h.item.block,
    }));
    paintQuick();
  }

  function paintQuick() {
    quickSel = 0;
    const frag = document.createDocumentFragment();

    if (!quickItems.length) {
      const li = document.createElement("li");
      li.className = "none";
      li.textContent = T("quick.noMatch");
      frag.appendChild(li);
    }

    quickItems.forEach((it, i) => {
      const li = document.createElement("li");
      if (i === 0) li.classList.add("sel");
      // One attribute per mode, so the arrow keys can find either kind of row
      if (it.symbol) li.dataset.block = it.block;
      else li.dataset.path = it.path;

      const n = markedText(it.name, it.namePos);
      n.className = "n";
      if (it.symbol) n.style.paddingLeft = Math.max(0, (it.level || 1) - 1) * 12 + "px";
      const d = markedText(it.symbol ? "L" + it.line : it.dir, it.dirPos);
      d.className = "d";
      li.append(n, d);

      li.addEventListener("click", () => runQuick(i));
      frag.appendChild(li);
    });

    quickList.replaceChildren(frag);
  }

  /** Open the highlighted row, whatever kind of palette it came from. */
  function runQuick(at) {
    const it = quickItems[at === undefined ? quickSel : at];
    if (!it) {
      closeQuick();
      return;
    }
    if (it.symbol) {
      closeQuick();
      if (typeof it.block === "number") gotoBlock(it.block);
      return;
    }
    post({ cmd: "open", path: it.path });
    closeQuick();
  }

  function moveQuick(delta) {
    const items = quickList.querySelectorAll("li[data-path], li[data-block]");
    if (!items.length) return;
    items[quickSel] && items[quickSel].classList.remove("sel");
    quickSel = (quickSel + delta + items.length) % items.length;
    items[quickSel].classList.add("sel");
    items[quickSel].scrollIntoView({ block: "nearest" });
  }

  /** Whatever the current palette mode wants to list for this query. */
  function refreshQuick() {
    if (quickMode === "symbol") renderSymbols(quickInput.value);
    else post({ cmd: "quick", query: quickInput.value });
  }

  quickInput.addEventListener("compositionstart", () => { composing = true; });
  quickInput.addEventListener("compositionend", () => {
    composing = false;
    clearTimeout(quickTimer);
    quickTimer = setTimeout(refreshQuick, 60);
  });

  quickInput.addEventListener("input", () => {
    if (composing) return; // wait for the IME to commit, or every pinyin keystroke would flash
    clearTimeout(quickTimer);
    quickTimer = setTimeout(refreshQuick, 60);
  });

  quickInput.addEventListener("keydown", (e) => {
    // While composing, arrows and Enter belong to the IME; do not steal them
    if (e.isComposing || composing) return;

    if (e.key === "ArrowDown") { moveQuick(1); e.preventDefault(); }
    else if (e.key === "ArrowUp") { moveQuick(-1); e.preventDefault(); }
    else if (e.key === "Enter") { runQuick(); e.preventDefault(); }
    else if (e.key === "Escape") { closeQuick(); e.preventDefault(); }
  });

  quickEl.addEventListener("mousedown", (e) => {
    if (e.target === quickEl) closeQuick();
  });

  btnQuick.addEventListener("click", () => openQuick("file"));
  btnSide.addEventListener("click", toggleSide);

  function toggleSide() {
    const off = document.body.classList.toggle("side-off");
    btnSide.classList.toggle("on", !off);
    setTimeout(() => scheduleOutlineSync(), 30);
  }

  /** Show the sidebar if it is hidden: a control inside it is useless while it is. */
  function revealSide() {
    if (document.body.classList.contains("side-off")) toggleSide();
  }

  /* ==================== public API ==================== */

  window.mdv = {
    tabs: onTabs,
    open(msg) {
      try { open(msg); } catch (e) { toast(T("toast.renderFailed") + e.message); console.error(e); }
    },
    patch(msg) {
      try { patch(msg); } catch (e) { toast(T("toast.patchFailed") + e.message); console.error(e); }
    },
    outline: renderOutline,
    tree: renderTreeChildren,
    treeStale,
    quick: renderQuick,
    empty,

    /// The scale Rust applied at startup, so the keys step from the right place
    zoom(level) {
      zoomLevel = Number(level) || 100;
    },
    /// Rust hands back the saved wrap preference at startup
    wrap(on) {
      applyWrap(!!on);
    },

    /// A path:line reference was clicked and Rust opened the file: land on the line
    gotoLine(line, end) {
      try { gotoLine(line, end); }
      catch (err) { console.error(err); }
    },

    /// Rust hands over the raw Markdown when the draft pad is asked for
    editText(text) {
      try { startEdit(String(text)); }
      catch (e) { toast(T("toast.renderFailed") + e.message); console.error(e); }
    },

    // Called by Rust when the language changes: repaint what the static pass
    // cannot reach, without touching the document or the scroll position.
    lang(code, pref) {
      window.MDV_setLang(code, pref);
      renderTree();
      paintEditLabels();
      scheduleOutlineSync();
      if (!docPath) empty();
    },
    toast,

    /// Called by Rust while a file is dragged over the window
    dragHover(on) {
      if (dropzoneEl) dropzoneEl.hidden = !on;
    },

    /// Called by Rust once the mermaid script has been injected
    mermaidLoaded() {
      try {
        const dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
        window.mermaid.initialize({
          startOnLoad: false,
          theme: dark ? "dark" : "default",
          securityLevel: "strict",
          fontFamily: "Microsoft YaHei UI, Segoe UI, sans-serif",
        });
      } catch (e) {
        console.error("mermaid init failed", e);
      }
      if (pendingMermaid.length) runMermaid(pendingMermaid.splice(0));
    },
  };

  /* ==================== selection -> quote ==================== */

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
    if (!sel || sel.isCollapsed) { toast(T("toast.selectFirst")); return; }

    const text = sel.toString().replace(/\s+$/, "");
    if (!text) { toast(T("toast.selectionEmpty")); return; }

    const blk = nearestBlock(sel.anchorNode);
    const index = blk ? els.indexOf(blk) : -1;

    // In a log the reference that matters is the line the selection starts on:
    // one block spans 120 lines, so the block range would point at the wrong row.
    const anchorEl = sel.anchorNode && sel.anchorNode.parentElement;
    const row = anchorEl ? anchorEl.closest(".pline") : null;
    const line = row ? Number(row.dataset.n) : undefined;

    // Report only which block; Rust resolves the line numbers from current state, so they never go stale
    post({ cmd: "quote", index, text, line });
  }

  /* ==================== find ==================== */

  // Ranges are handed to the CSS Custom Highlight API instead of being wrapped in
  // <mark>: the document is rewritten by every incremental patch, and any markup
  // injected here would be destroyed by the next one.
  let findOpen = false;
  let findRanges = [];
  let findIndex = -1;
  let findTimer = 0;
  const FIND_LIMIT = 4000;   // stops a pathological query from freezing the UI

  const findBarEl = document.getElementById("find");
  const findInputEl = document.getElementById("find-input");
  const findCountEl = document.getElementById("find-count");

  function highlightsSupported() {
    return typeof CSS !== "undefined" && !!CSS.highlights && typeof Highlight !== "undefined";
  }

  function refreshFindCount() {
    if (!findCountEl) return;
    if (!findInputEl.value) {
      findCountEl.textContent = "";
      findCountEl.classList.remove("miss");
      return;
    }
    if (!findRanges.length) {
      // An unfinished regex is not the same answer as "this word is not here"
      findCountEl.textContent = findPattern() ? T("find.none") : T("find.invalid");
      findCountEl.classList.add("miss");
      return;
    }
    findCountEl.classList.remove("miss");
    findCountEl.textContent = (findIndex + 1) + " / " + findRanges.length;
  }

  function paintFind() {
    if (!highlightsSupported()) return;
    const all = new Highlight();
    findRanges.forEach((r) => { try { all.add(r); } catch (e) { /* detached node */ } });
    CSS.highlights.set("mdv-find", all);

    if (findIndex >= 0 && findRanges[findIndex]) {
      const cur = new Highlight();
      try { cur.add(findRanges[findIndex]); } catch (e) { /* detached node */ }
      CSS.highlights.set("mdv-find-current", cur);
    } else {
      CSS.highlights.delete("mdv-find-current");
    }
  }

  function clearFind() {
    findRanges = [];
    findIndex = -1;
    if (highlightsSupported()) {
      CSS.highlights.delete("mdv-find");
      CSS.highlights.delete("mdv-find-current");
    }
  }

  // Find options, as in VS Code: case, whole word and regex, off by default so a plain
  // search matches what the eye does.
  const findOpts = { caseSensitive: false, word: false, regex: false };

  /** The pattern for the current query and options, or null when it does not compile. */
  function findPattern() {
    const raw = findInputEl.value || "";
    if (!raw) return null;
    const flags = findOpts.caseSensitive ? "g" : "gi";
    try {
      if (findOpts.regex) return new RegExp(raw, flags);
      const escaped = raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      if (!findOpts.word) return new RegExp(escaped, flags);
      // A word boundary only exists next to word characters; wrapping a needle that
      // starts with punctuation would match nothing at all
      const pre = /^\w/.test(raw) ? "\\b" : "";
      const post = /\w$/.test(raw) ? "\\b" : "";
      return new RegExp(pre + escaped + post, flags);
    } catch (e) {
      return null; // an unfinished regex is not an error worth shouting about
    }
  }

  function runFind(keepIndex) {
    const re = findPattern();
    const previous = findIndex;
    clearFind();
    if (!re) { refreshFindCount(); return; }

    search: for (const blk of els) {
      const walker = document.createTreeWalker(blk, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        const hay = node.nodeValue;
        re.lastIndex = 0;
        let m;
        while ((m = re.exec(hay))) {
          if (!m[0].length) { re.lastIndex += 1; continue; } // zero-width: never loop
          const range = document.createRange();
          range.setStart(node, m.index);
          range.setEnd(node, m.index + m[0].length);
          findRanges.push(range);
          if (findRanges.length >= FIND_LIMIT) break search;
        }
      }
    }

    if (findRanges.length) {
      findIndex = keepIndex && previous >= 0 ? Math.min(previous, findRanges.length - 1) : 0;
    }
    paintFind();
    refreshFindCount();
    if (findIndex >= 0) scrollToFind(false);
  }

  // Center the current match only when it is actually off screen, so stepping
  // through nearby hits does not make the page jump on every keystroke.
  function scrollToFind(force) {
    const range = findRanges[findIndex];
    if (!range) return;
    const rect = range.getBoundingClientRect();
    if (!rect || (rect.width === 0 && rect.height === 0)) return;
    const box = scroller.getBoundingClientRect();
    const off = rect.top < box.top + 40 || rect.bottom > box.bottom - 40;
    if (!off && !force) return;
    setStick(false);
    scroller.scrollTop += rect.top - box.top - box.height / 3;
  }

  function stepFind(delta) {
    if (!findRanges.length) return;
    findIndex = (findIndex + delta + findRanges.length) % findRanges.length;
    paintFind();
    refreshFindCount();
    scrollToFind(true);
  }

  function openFind() {
    if (!findBarEl) return;
    findBarEl.hidden = false;
    findOpen = true;
    findInputEl.focus();
    findInputEl.select();
    if (findInputEl.value) runFind(true);
  }

  function closeFind() {
    if (!findBarEl) return;
    findBarEl.hidden = true;
    findOpen = false;
    clearFind();
    findInputEl.blur();
    scroller.focus();
  }

  if (findBarEl) {
    const findCaseEl = document.getElementById("find-case");
    const findWordEl = document.getElementById("find-word");
    const findRegexEl = document.getElementById("find-regex");

    /** Labels and the on/off state of the three option toggles. */
    function paintFindOptions() {
      const pairs = [
        [findCaseEl, "find.case", findOpts.caseSensitive],
        [findWordEl, "find.word", findOpts.word],
        [findRegexEl, "find.regex", findOpts.regex],
      ];
      for (const [el, key, on] of pairs) {
        if (!el) continue;
        el.title = T(key) + " (" + T("find.optionKey") + ")";
        el.classList.toggle("on", !!on);
        el.setAttribute("aria-pressed", on ? "true" : "false");
      }
    }

    function toggleFindOption(which) {
      findOpts[which] = !findOpts[which];
      paintFindOptions();
      if (findInputEl.value) runFind(true);
      else refreshFindCount();
    }

    if (findCaseEl) findCaseEl.addEventListener("click", () => toggleFindOption("caseSensitive"));
    if (findWordEl) findWordEl.addEventListener("click", () => toggleFindOption("word"));
    if (findRegexEl) findRegexEl.addEventListener("click", () => toggleFindOption("regex"));
    paintFindOptions();

    findInputEl.addEventListener("input", () => {
      clearTimeout(findTimer);
      findTimer = setTimeout(() => runFind(false), 120);
    });
    findInputEl.addEventListener("keydown", (e) => {
      // Alt+C / Alt+W / Alt+R are VS Code's own toggles for these three
      if (e.altKey && !e.ctrlKey && !e.metaKey) {
        const k = (e.key || "").toLowerCase();
        if (k === "c") { toggleFindOption("caseSensitive"); e.preventDefault(); return; }
        if (k === "w") { toggleFindOption("word"); e.preventDefault(); return; }
        if (k === "r") { toggleFindOption("regex"); e.preventDefault(); return; }
      }
      if (e.key === "Enter") {
        e.preventDefault();
        stepFind(e.shiftKey ? -1 : 1);
      } else if ((e.ctrlKey || e.metaKey) && (e.key === "p" || e.key === "P")) {
        // Ctrl+P works from here too: opening a file is not something you stop
        // wanting because the find box had focus.
        e.preventDefault();
        closeFind();
        openQuick("file");
      } else if (e.key === "Escape") {
        e.preventDefault();
        closeFind();
      }
    });
    document.getElementById("find-prev").addEventListener("click", () => stepFind(-1));
    document.getElementById("find-next").addEventListener("click", () => stepFind(1));
    document.getElementById("find-close").addEventListener("click", closeFind);
  }

  // Incremental updates replace text nodes, which invalidates every range. Re-run
  // rather than leaving stale marks pointing at detached nodes.
  if (window.mdv && window.mdv.patch) {
    const patchBeforeFind = window.mdv.patch;
    window.mdv.patch = function (msg) {
      patchBeforeFind(msg);
      if (findOpen) runFind(true);
    };
  }

  /* ==================== keyboard ==================== */

  const LINE = 62;

  document.addEventListener("keydown", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    // The tree owns the keyboard while it has focus: its own handler took the arrows,
    // and j/k must not scroll the document out from under the cursor.
    if (document.activeElement === treeEl) return;

    const k = e.key;

    if ((e.ctrlKey || e.metaKey) && (k === "f" || k === "F")) {
      e.preventDefault();
      openFind();
      return;
    }
    // vim habit: `/` finds. Safe here, because keys are ignored while an input
    // has focus, so typing a slash into the find box still types a slash.
    if (k === "/" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      openFind();
      return;
    }
    const ctrl = e.ctrlKey || e.metaKey;

    if (ctrl && !e.shiftKey && (k === "p" || k === "P")) { openQuick("file"); e.preventDefault(); return; }
    // VS Code: Ctrl+Shift+O jumps to a heading by name
    if (ctrl && e.shiftKey && (k === "o" || k === "O")) { openQuick("symbol"); e.preventDefault(); return; }
    // New file, and the draft pad's toggle. Ctrl+S belongs to the pad, but it must be
    // swallowed everywhere: the WebView's own "save page" dialog is not this app.
    if (ctrl && !e.shiftKey && (k === "n" || k === "N")) { openNewName(); e.preventDefault(); return; }
    if (ctrl && !e.shiftKey && (k === "e" || k === "E")) { toggleEdit(); e.preventDefault(); return; }
    if (ctrl && (k === "s" || k === "S")) { saveEdit(); e.preventDefault(); return; }
    // Shift variants have their own branches below (Ctrl+Shift+E is the file tree)
    // Zoom: the whole page, so a report and its tree stay in proportion
    if (ctrl && (k === "=" || k === "+" || k === "Add")) { setZoom(zoomLevel + ZOOM_STEP); e.preventDefault(); return; }
    if (ctrl && (k === "-" || k === "_" || k === "Subtract")) { setZoom(zoomLevel - ZOOM_STEP); e.preventDefault(); return; }
    if (ctrl && k === "0") { setZoom(100); e.preventDefault(); return; }
    // Alt+Z, straight from VS Code: long code lines wrap or do not
    if (e.altKey && !ctrl && (k === "z" || k === "Z")) { toggleWrap(); e.preventDefault(); return; }
    if (ctrl && (k === "b" || k === "B")) { toggleSide(); e.preventDefault(); return; }
    // VS Code: Ctrl+Shift+E puts the keyboard in the file list
    if (ctrl && e.shiftKey && (k === "e" || k === "E")) { treeFocus(); e.preventDefault(); return; }
    if (ctrl && (k === "w" || k === "W")) { post({ cmd: "close", id: activeTab }); e.preventDefault(); return; }
    // Shift makes `key` an uppercase "T", so both cases are matched
    if (ctrl && e.shiftKey && (k === "t" || k === "T")) { post({ cmd: "reopen" }); e.preventDefault(); return; }
    if (ctrl && (k === "r" || k === "R")) { post({ cmd: "reload" }); e.preventDefault(); return; }
    if (ctrl && k === "Tab") {
      post({ cmd: e.shiftKey ? "prev" : "next" });
      e.preventDefault();
      return;
    }
    // Reading history: the outline and footnote links move you somewhere, and this
    // is the way back. Alt+Left is the browser instinct, so it should work here too.
    if (e.altKey && !ctrl && (k === "ArrowLeft" || k === "ArrowRight")) {
      navStep(k === "ArrowLeft");
      e.preventDefault();
      return;
    }
    if (ctrl || e.altKey) return;

    // F8 walks the marked lines of a log, as it walks problems in VS Code
    if (k === "F8") { stepMark(e.shiftKey ? -1 : 1); e.preventDefault(); return; }

    const page = scroller.clientHeight * 0.85;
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
        toast(stick ? T("toast.following") : T("toast.paused"));
        break;
      case "y": copyQuote(); return;
      case "Escape":
        if (!quickEl.hidden) closeQuick();
        else window.getSelection().removeAllRanges();
        return;
      default: return;
    }

    requestAnimationFrame(() => { if (atBottom()) setStick(true); });
  });

  /* ==================== boot ==================== */

  function boot() {
    btnSide.classList.add("on");
    post({ cmd: "ready" });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }
})();
