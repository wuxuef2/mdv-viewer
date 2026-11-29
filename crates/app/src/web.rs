//! 把三个静态前端文件内联进一个 HTML 字符串。
//!
//! 刻意不做前端构建：没有 npm、没有 bundler、没有 node_modules。
//! 改完 `web/*` 重新 `cargo run` 即可生效。

const HTML: &str = include_str!("../../../web/index.html");
const CSS: &str = include_str!("../../../web/style.css");
const JS: &str = include_str!("../../../web/app.js");

pub fn page() -> String {
    HTML.replace("/*{{CSS}}*/", CSS)
        .replace("//{{JS}}", JS)
}
