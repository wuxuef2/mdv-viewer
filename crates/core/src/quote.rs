//! Quote back-reference: turn "this paragraph I just read" into something an agent can locate exactly.
//!
//! Output looks like:
//! ```text
//! @reports/audit.md:142-158
//! > first selected line
//! > second selected line
//! ```
//! The agent does not need you to restate context; the line numbers are enough.

/// Build the quote block.
pub fn build(path_display: &str, line_start: u32, line_end: u32, text: &str) -> String {
    let span = if line_start == line_end {
        format!("{line_start}")
    } else {
        format!("{line_start}-{line_end}")
    };

    let mut out = String::with_capacity(text.len() + 64);
    out.push('@');
    out.push_str(path_display);
    out.push(':');
    out.push_str(&span);
    out.push('\n');

    for line in text.lines() {
        out.push_str("> ");
        out.push_str(line);
        out.push('\n');
    }

    // Drop the trailing newline so it pastes straight into a conversation
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_uses_bare_number() {
        let q = build("a.md", 12, 12, "一行内容");
        assert_eq!(q, "@a.md:12\n> 一行内容");
    }

    #[test]
    fn multi_line_range() {
        let q = build("reports/x.md", 142, 158, "第一行\n第二行");
        assert_eq!(q, "@reports/x.md:142-158\n> 第一行\n> 第二行");
    }

    #[test]
    fn empty_lines_become_empty_quote_markers() {
        let q = build("a.md", 1, 3, "顶\n\n底");
        assert_eq!(q, "@a.md:1-3\n> 顶\n> \n> 底");
    }
}
