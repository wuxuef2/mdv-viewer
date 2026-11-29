/* Light / dark / auto.
 *
 * Resolution lives in the browser because it is the only thing that can see
 * `prefers-color-scheme`. Rust stores the preference and passes it in at page
 * build time (`MDV_THEME_PREF`), so the very first paint is already the right
 * theme instead of flashing the default one.
 *
 * This file loads in <head>, before the body exists, which is the point: setting
 * the attribute here happens before first paint.
 */
(function () {
  "use strict";

  var pref =
    window.MDV_THEME_PREF === "light" || window.MDV_THEME_PREF === "dark"
      ? window.MDV_THEME_PREF
      : "auto";

  var media = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;
  var lastSent = "";

  function resolved() {
    if (pref !== "auto") return pref;
    return media && media.matches ? "light" : "dark";
  }

  function paint() {
    var theme = resolved();
    document.documentElement.setAttribute("data-theme", theme);

    // The title bar belongs to the OS, so it has to be told separately.
    if (theme !== lastSent) {
      lastSent = theme;
      try {
        window.ipc.postMessage(JSON.stringify({ cmd: "resolved-theme", value: theme }));
      } catch (e) {
        /* no ipc yet: the next paint will retry */
      }
    }

    var btn = document.getElementById("btn-theme");
    if (btn && window.MDV_T) {
      btn.textContent = theme === "light" ? "☀" : "☾";
      btn.title = window.MDV_T("theme." + pref) + " · " + window.MDV_T("theme.hint");
      btn.classList.toggle("on", pref !== "auto");
    }
  }

  /** Called by Rust when the button was clicked or the preference loaded. */
  window.MDV_setTheme = function (next) {
    if (next === "light" || next === "dark" || next === "auto") pref = next;
    paint();
  };

  /** Re-render the button after a language change. */
  window.MDV_paintTheme = paint;

  paint();
  if (media && media.addEventListener) media.addEventListener("change", paint);

  document.addEventListener("DOMContentLoaded", function () {
    var btn = document.getElementById("btn-theme");
    if (!btn) return;
    btn.addEventListener("click", function () {
      try {
        window.ipc.postMessage(JSON.stringify({ cmd: "set-theme", value: "cycle" }));
      } catch (e) {
        console.error("ipc unavailable", e);
      }
    });
    paint();
  });
})();
