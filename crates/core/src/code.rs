//! Source-code rendering: a `.rs` / `.py` / `.ts` file read as code, not as a log.
//!
//! The line grid is `plain`'s -- one row per source line, each row numbered --
//! but everything that made a log a log is deliberately switched off. A code line
//! that says `Error` is not an error, a line starting with `[` is not a timestamp,
//! and a stack frame is just a line starting with `at`, so none of the level
//! tinting, timestamp dimming or traceback grouping applies here.
//!
//! What is added instead: the grammar name, so the frontend can colour the block
//! (Rust has no highlighter, and `web/vendor` already ships one), and an empty
//! outline, because the interesting lines of a source file cannot be found
//! without understanding the language, and a wrong outline is worse than none.

use crate::block::{Block, OutlineItem};
use crate::plain::{esc, push_block, push_escaped, LINES_PER_BLOCK};
use std::fmt::Write as _;
use std::path::Path;

/// Extensions rendered as source code, with the highlight.js grammar for each.
///
/// A fixed table, not content sniffing, for the same reason `plain::is_plain_path`
/// is one: the same file must not render differently depending on whether its
/// first line happens to look like Go.
///
/// Grammar names are the ones the vendored highlight.js knows (the version and
/// the full list are pinned in `web/vendor/README.md`). `None` means "source code,
/// but the bundle has no grammar for it": the file still opens, numbered, just
/// flat -- which is a better answer than refusing to show it.
const EXTENSIONS: &[(&str, Option<&str>)] = &[
    // Systems
    ("rs", Some("rust")),
    ("c", Some("c")),
    ("h", Some("c")),
    ("cc", Some("cpp")),
    ("cpp", Some("cpp")),
    ("cxx", Some("cpp")),
    ("hpp", Some("cpp")),
    ("hh", Some("cpp")),
    ("hxx", Some("cpp")),
    ("ipp", Some("cpp")),
    ("inl", Some("cpp")),
    ("m", Some("objectivec")),
    ("mm", Some("objectivec")),
    ("go", Some("go")),
    // `.wat` is the text form; a `.wasm` file is binary and is not listed
    ("wat", Some("wasm")),
    // JVM and friends
    ("java", Some("java")),
    ("kt", Some("kotlin")),
    ("kts", Some("kotlin")),
    ("scala", None),
    ("groovy", None),
    ("gradle", None),
    ("clj", None),
    ("cljs", None),
    // .NET
    ("cs", Some("csharp")),
    ("vb", Some("vbnet")),
    ("vbs", Some("vbnet")),
    ("fs", None),
    // Scripting
    ("py", Some("python")),
    ("pyi", Some("python")),
    ("pyw", Some("python")),
    ("js", Some("javascript")),
    ("mjs", Some("javascript")),
    ("cjs", Some("javascript")),
    ("jsx", Some("javascript")),
    ("ts", Some("typescript")),
    ("tsx", Some("typescript")),
    ("mts", Some("typescript")),
    ("cts", Some("typescript")),
    ("rb", Some("ruby")),
    ("rake", Some("ruby")),
    ("gemspec", Some("ruby")),
    ("php", Some("php")),
    ("phtml", Some("php")),
    ("pl", Some("perl")),
    ("pm", Some("perl")),
    ("lua", Some("lua")),
    ("r", Some("r")),
    ("dart", None),
    ("jl", None),
    ("ex", None),
    ("exs", None),
    ("erl", None),
    ("hs", None),
    ("ml", None),
    ("nim", None),
    ("zig", None),
    ("sol", None),
    ("vue", None),
    ("svelte", None),
    // Shells. PowerShell has no grammar in the bundle and is deliberately left
    // flat instead of being coloured as POSIX shell, which would be wrong.
    ("sh", Some("bash")),
    ("bash", Some("bash")),
    ("zsh", Some("bash")),
    ("ksh", Some("bash")),
    ("ps1", None),
    ("psm1", None),
    ("psd1", None),
    ("bat", None),
    ("cmd", None),
    // Data and markup
    ("html", Some("xml")),
    ("htm", Some("xml")),
    ("xhtml", Some("xml")),
    ("svg", Some("xml")),
    ("xml", Some("xml")),
    ("xsl", Some("xml")),
    ("xslt", Some("xml")),
    ("xsd", Some("xml")),
    ("plist", Some("xml")),
    ("css", Some("css")),
    ("scss", Some("scss")),
    ("sass", Some("scss")),
    ("less", Some("less")),
    ("json", Some("json")),
    ("jsonc", Some("json")),
    ("json5", Some("json")),
    ("geojson", Some("json")),
    ("webmanifest", Some("json")),
    ("yaml", Some("yaml")),
    ("yml", Some("yaml")),
    ("toml", Some("ini")),
    ("ini", Some("ini")),
    ("cfg", Some("ini")),
    ("conf", Some("ini")),
    ("properties", Some("ini")),
    ("sql", Some("sql")),
    ("graphql", Some("graphql")),
    ("gql", Some("graphql")),
    ("diff", Some("diff")),
    ("patch", Some("diff")),
];

/// Files whose name *is* the language, because they have no extension.
///
/// A Dockerfile gets the shell grammar: its `RUN` lines are shell, its comments
/// and quoting are shell, and the instructions in between simply stay plain.
const NAMED: &[(&str, Option<&str>)] = &[
    ("makefile", Some("makefile")),
    ("gnumakefile", Some("makefile")),
    ("dockerfile", Some("bash")),
    ("containerfile", Some("bash")),
];

/// The grammar for this path.
///
/// `Some(Some("rust"))` is coloured Rust, `Some(None)` is source code the vendored
/// bundle cannot colour, and `None` means the path is not source code at all.
fn grammar(path: &Path) -> Option<Option<&'static str>> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if let Some(hit) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return Some(hit.1);
        }
    }

    let ext = path.extension().and_then(|e| e.to_str())?;
    EXTENSIONS
        .iter()
        .find(|(e, _)| e.eq_ignore_ascii_case(ext))
        .map(|(_, g)| *g)
}

/// True for a path this module renders. Cheap, and the only question most callers ask.
pub fn is_code_path(path: &Path) -> bool {
    grammar(path).is_some()
}

/// The highlight.js language id for a path, or `None` when there is no grammar.
pub fn language(path: &Path) -> Option<&'static str> {
    grammar(path).flatten()
}

/// Split source text into blocks: one block per [`LINES_PER_BLOCK`] lines, one row
/// per line, with the grammar carried on the block so the frontend can colour it.
///
/// `skipped_bytes` is what the caller dropped from the end of the file; it is
/// announced in a header block, so a truncated file never pretends to be whole.
pub fn render(
    text: &str,
    skipped_bytes: usize,
    lang: Option<&str>,
) -> (Vec<Block>, Vec<OutlineItem>) {
    let mut blocks: Vec<Block> = Vec::new();

    if skipped_bytes > 0 {
        let note = format!(
            "<div class=\"pnote\"><span data-i18n-key=\"code.truncated\"></span>\
             <span class=\"pnum\">{:.1} MB</span></div>",
            skipped_bytes as f64 / (1024.0 * 1024.0)
        );
        push_block(&mut blocks, note, 0, 0);
    }

    // The grammar rides on the block: the frontend colours a block at a time, and
    // it needs no other state to know what to colour.
    let lang_attr = match lang {
        Some(l) => format!(" data-lang=\"{}\"", esc(l)),
        None => String::new(),
    };

    let lines: Vec<&str> = text.lines().collect();
    for (chunk_index, chunk) in lines.chunks(LINES_PER_BLOCK).enumerate() {
        let first_line = chunk_index * LINES_PER_BLOCK + 1;

        let mut html = String::with_capacity(chunk.len() * 96);
        html.push_str("<div class=\"pblock\"");
        html.push_str(&lang_attr);
        html.push('>');
        for (offset, line) in chunk.iter().enumerate() {
            let number = first_line + offset;
            // No level or trace classes here: in code they would be guesses about
            // meaning, and a red line in the middle of a function is a false alarm.
            let _ = write!(
                html,
                "<div class=\"pline\" data-n=\"{number}\"><a class=\"dno plno\" data-line=\"{number}\">{number}</a><span class=\"ptext\">"
            );
            push_escaped(&mut html, line);
            html.push_str("</span></div>");
        }
        html.push_str("</div>");

        let last_line = first_line + chunk.len() - 1;
        push_block(&mut blocks, html, first_line as u32, last_line as u32);
    }

    (blocks, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_extensions_are_recognised() {
        assert!(is_code_path(Path::new("src/main.rs")));
        assert!(is_code_path(Path::new("a/b/App.tsx")));
        assert!(is_code_path(Path::new("Cargo.toml")));
        assert!(is_code_path(Path::new("deploy/Dockerfile")));
        assert!(is_code_path(Path::new("scripts/publish.ps1")));

        // Markdown and the plain-text formats belong to the other renderer
        assert!(!is_code_path(Path::new("report.md")));
        assert!(!is_code_path(Path::new("run.log")));
        assert!(!is_code_path(Path::new("notes.txt")));
        assert!(!is_code_path(Path::new("Makefile.txt")), "the name must match exactly");
        assert!(!is_code_path(Path::new("shot.png")));
        assert!(!is_code_path(Path::new("archive.zip")));
    }

    #[test]
    fn language_comes_from_the_extension_not_the_content() {
        assert_eq!(language(Path::new("main.rs")), Some("rust"));
        assert_eq!(language(Path::new("A.PY")), Some("python"));
        assert_eq!(language(Path::new("CMakeLists.txt")), None, "not a code extension");
        assert_eq!(language(Path::new("Makefile")), Some("makefile"));
        // A grammar the bundle does not have is still a readable source file
        assert_eq!(language(Path::new("x.ps1")), None);
        assert!(is_code_path(Path::new("x.ps1")));
    }

    #[test]
    fn every_line_becomes_a_numbered_row() {
        let text = "fn main() {\n    println!(\"hi\");\n}\n";
        let (blocks, _) = render(text, 0, Some("rust"));
        assert_eq!(blocks.len(), 1);
        let html = &blocks[0].html;
        assert!(html.starts_with("<div class=\"pblock\" data-lang=\"rust\">"));
        assert_eq!(html.matches("class=\"pline\"").count(), 3);
        assert!(html.contains("data-n=\"2\""));
        assert!(html.contains(">    println!(&quot;hi&quot;);<"), "indentation survives");
    }

    /// The whole reason code is not routed through `plain::render`: a log tints a
    /// line that mentions an error, and in source code that is noise.
    #[test]
    fn code_lines_are_never_tinted_as_errors() {
        let text = "ERROR_LOG: failed to open\n  at foo (bar.go:12)\n[14:22:01] INFO seeded\n";
        let (blocks, outline) = render(text, 0, Some("go"));
        let html = &blocks[0].html;
        assert!(!html.contains("plog-"), "no log level classes in a code block");
        assert!(!html.contains("class=\"pts\""), "no timestamp splitting either");
        assert!(outline.is_empty(), "no error lines in a code outline");
        // The rows keep the exact text, including the part a log would have dimmed
        assert!(html.contains(">ERROR_LOG: failed to open<"));
    }

    #[test]
    fn long_files_are_chunked_and_keep_numbering() {
        let text = (1..=(LINES_PER_BLOCK * 2 + 3))
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (blocks, _) = render(&text, 0, None);
        assert_eq!(blocks.len(), 3);
        assert!(blocks[0].html.starts_with("<div class=\"pblock\">"), "no grammar, no attribute");
        assert!(blocks[2].html.contains(&format!("data-n=\"{}\"", LINES_PER_BLOCK * 2 + 1)));
    }

    #[test]
    fn a_truncated_file_says_so() {
        let (blocks, _) = render("fn main() {}\n", 2 * 1024 * 1024, Some("rust"));
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].html.contains("data-i18n-key=\"code.truncated\""));
        assert!(blocks[0].html.contains("2.0 MB"));
        assert!(blocks[1].html.contains("data-lang=\"rust\""), "the content keeps its grammar");
    }

    #[test]
    fn html_is_escaped_so_code_cannot_inject_markup() {
        let (blocks, _) = render("<script>alert(1)</script>\n", 0, Some("xml"));
        assert!(blocks[0].html.contains("&lt;script&gt;"));
        assert!(!blocks[0].html.contains("<script>"));
    }

    #[test]
    fn empty_input_renders_nothing() {
        let (blocks, outline) = render("", 0, Some("rust"));
        assert!(blocks.is_empty());
        assert!(outline.is_empty());
    }
}
