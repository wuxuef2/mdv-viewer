//! Inline the static frontend files into a single HTML string.
//!
//! Deliberately no frontend build step: no npm, no bundler, no node_modules.
//! Edit `web/*`, run `cargo run` again, done.
//!
//! `i18n.js` is a separate file on purpose: the translation table can then be
//! edited without touching any logic.
//!
//! mermaid is the exception: its bundle is 5.5MB, which would slow cold start and multiply
//! the binary. So it is **gzip-embedded and injected on demand**: only when a document really
//! contains a mermaid block does the decompressed script reach the page.

use std::io::Read;
use std::sync::OnceLock;

const HTML: &str = include_str!("../../../web/index.html");
const CSS: &str = include_str!("../../../web/style.css");
const THEME: &str = include_str!("../../../web/theme.js");
const I18N: &str = include_str!("../../../web/i18n.js");
const JS: &str = include_str!("../../../web/app.js");

/// The gzipped mermaid UMD build (5.49MB -> 1.59MB)
const MERMAID_GZ: &[u8] = include_bytes!("../../../web/vendor/mermaid.min.js.gz");

/// highlight.js, gzipped (119KB -> 40KB). Chosen over syntect after measuring:
/// syntect would add roughly 1MB to the binary, this adds 40KB and runs in the
/// WebView we already pay for.
const HIGHLIGHT_GZ: &[u8] = include_bytes!("../../../web/vendor/highlight.min.js.gz");

pub fn page() -> String {
    // The saved theme is baked into the page: resolving it after load would flash
    // the default theme on every start.
    let theme_pref = format!("window.MDV_THEME_PREF={:?};", crate::i18n::theme().code());

    HTML.replace("/*{{CSS}}*/", CSS)
        .replace("//{{THEME_PREF}}", &theme_pref)
        .replace("//{{THEME}}", THEME)
        .replace("//{{I18N}}", I18N)
        .replace("//{{JS}}", JS)
}

/// Decompress the mermaid script, once.
pub fn mermaid_js() -> Option<&'static str> {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();

    CACHE
        .get_or_init(|| {
            let mut decoder = flate2::read::GzDecoder::new(MERMAID_GZ);
            let mut out = String::with_capacity(6 * 1024 * 1024);
            decoder.read_to_string(&mut out).ok().map(|_| out)
        })
        .as_deref()
}

/// Decompress highlight.js, once. Pushed before the first document so the very
/// first render is already coloured, instead of flashing grey and then repainting.
pub fn highlight_js() -> Option<&'static str> {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();

    CACHE
        .get_or_init(|| {
            let mut decoder = flate2::read::GzDecoder::new(HIGHLIGHT_GZ);
            let mut out = String::with_capacity(512 * 1024);
            decoder.read_to_string(&mut out).ok().map(|_| out)
        })
        .as_deref()
}
