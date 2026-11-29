//! 把三个静态前端文件内联进一个 HTML 字符串。
//!
//! 刻意不做前端构建：没有 npm、没有 bundler、没有 node_modules。
//! 改完 `web/*` 重新 `cargo run` 即可生效。
//!
//! mermaid 是个例外：它的 bundle 有 5.5MB，直接内联会让冷启动慢下来、
//! 二进制也翻几倍。所以**压缩内嵌、按需注入**：只有文档里真出现 mermaid 块，
//! 才把解压后的脚本喂给页面。

use std::io::Read;
use std::sync::OnceLock;

const HTML: &str = include_str!("../../../web/index.html");
const CSS: &str = include_str!("../../../web/style.css");
const JS: &str = include_str!("../../../web/app.js");

/// gzip 过的 mermaid UMD 构建（5.49MB → 1.59MB）
const MERMAID_GZ: &[u8] = include_bytes!("../../../web/vendor/mermaid.min.js.gz");

pub fn page() -> String {
    HTML.replace("/*{{CSS}}*/", CSS)
        .replace("//{{JS}}", JS)
}

/// 解压 mermaid 脚本（只解一次）。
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
