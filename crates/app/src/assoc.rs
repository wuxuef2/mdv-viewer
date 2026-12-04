//! Registering mdv as the handler for Markdown files.
//!
//! Windows keeps per-user file associations under `HKCU\Software\Classes`, so none of
//! this needs an administrator. What it does need is honesty about one thing: since
//! Windows 8 the *default* handler for an extension is guarded by a hash
//! (`Explorer\FileExts\.md\UserChoice`) that no application may write. So this module
//! registers mdv with the shell -- the ProgID, its command and icon, the extension's
//! `OpenWithProgids` list -- and sets the extension's default for the case where the
//! user has not picked one yet. It then says, in the terminal, that one click in
//! "Open with -> Always" finishes the job when Windows has already made a choice.
//!
//! Writes go through `reg.exe` rather than a registry crate: this is a handful of
//! values behind a flag, and the project's rule is no new dependency without a reason.
//! Everything that decides *what* to write is pure data ([`Op`]), so the plan is unit
//! tested without touching a real registry.

use std::path::Path;

/// The ProgID mdv registers for. Tools show it, so it reads like a name.
const PROGID: &str = "mdv.Markdown";

/// The name Explorer's "Open with" list shows.
const FRIENDLY: &str = "mdv Markdown";

/// Extensions bound when `--ext` is not given: the two Markdown spellings.
const DEFAULT_EXTS: &[&str] = &["md", "markdown"];

/// One thing to write, kept as data so the plan can be asserted in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Set a string value; `name` of `None` means the key's own default value.
    Set {
        key: String,
        name: Option<String>,
        value: String,
    },
    /// Create an empty `REG_NONE` value. `OpenWithProgids` and `SupportedTypes` are
    /// read by *name*, so the emptiness is the point.
    Mark { key: String, name: String },
    /// Delete one value; `name` of `None` means the key's default value.
    Delete { key: String, name: Option<String> },
    /// Delete a key and everything under it.
    DeleteKey { key: String },
}

/// The extensions to bind: comma separated, with or without dots, case folded.
///
/// Anything that is not a plausible extension is dropped rather than turned into a
/// registry key: this list reaches `reg.exe` as argv, and a typo must not create a
/// key with a path separator in its name.
pub fn parse_exts(list: Option<&str>) -> Vec<String> {
    let default = DEFAULT_EXTS.join(",");
    let raw = list.unwrap_or(&default);
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let ext = part
            .trim()
            .trim_start_matches('.')
            .trim()
            .to_ascii_lowercase();
        let usable = !ext.is_empty()
            && ext.len() <= 16
            && ext.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if usable && !out.contains(&ext) {
            out.push(ext);
        }
    }
    out
}

/// What `--register` writes, in order.
pub fn register_plan(exe: &Path, exts: &[String]) -> Vec<Op> {
    let command = format!("\"{}\" \"%1\"", exe.display());
    let classes = |tail: &str| format!("HKCU\\Software\\Classes\\{tail}");

    let mut ops = vec![
        Op::Set {
            key: classes(PROGID),
            name: None,
            value: FRIENDLY.to_string(),
        },
        Op::Set {
            key: classes(&format!("{PROGID}\\DefaultIcon")),
            name: None,
            value: format!("\"{}\",0", exe.display()),
        },
        Op::Set {
            key: classes(&format!("{PROGID}\\shell\\open\\command")),
            name: None,
            value: command.clone(),
        },
        // The same command registered for the executable itself: this is what puts
        // mdv in "Open with" for extensions nobody wrote a ProgID for.
        Op::Set {
            key: classes("Applications\\mdv.exe\\shell\\open\\command"),
            name: None,
            value: command,
        },
    ];

    for ext in exts {
        ops.push(Op::Mark {
            key: classes(&format!(".{ext}\\OpenWithProgids")),
            name: PROGID.to_string(),
        });
        // The default handler, for a machine where Windows has no choice recorded yet
        ops.push(Op::Set {
            key: classes(&format!(".{ext}")),
            name: None,
            value: PROGID.to_string(),
        });
        ops.push(Op::Mark {
            key: classes("Applications\\mdv.exe\\SupportedTypes"),
            name: format!(".{ext}"),
        });
    }

    ops
}

/// What `--unregister` removes: exactly the keys and values above, and the extension's
/// default only when it still points at mdv (a default the user has since changed is
/// theirs, not ours).
pub fn unregister_plan(exts: &[String], default_of: impl Fn(&str) -> Option<String>) -> Vec<Op> {
    let classes = |tail: &str| format!("HKCU\\Software\\Classes\\{tail}");
    let mut ops = vec![
        Op::DeleteKey {
            key: classes(PROGID),
        },
        Op::DeleteKey {
            key: classes("Applications\\mdv.exe"),
        },
    ];

    for ext in exts {
        ops.push(Op::Delete {
            key: classes(&format!(".{ext}\\OpenWithProgids")),
            name: Some(PROGID.to_string()),
        });
        if default_of(ext).as_deref() == Some(PROGID) {
            ops.push(Op::Delete {
                key: classes(&format!(".{ext}")),
                name: None,
            });
        }
    }
    ops
}

/// Register, print what happened, and hand back a process exit code.
pub fn register(exts: &[String]) -> i32 {
    if !cfg!(target_os = "windows") {
        eprintln!("mdv: file associations are a Windows feature; nothing to do here");
        return 2;
    }
    if exts.is_empty() {
        eprintln!("mdv: --ext listed no usable extension");
        return 2;
    }

    let Some(exe) = current_exe() else {
        return 1;
    };
    let ops = register_plan(&exe, exts);
    match apply(&ops) {
        Ok(()) => {
            notify_shell();
            let list: Vec<String> = exts.iter().map(|e| format!(".{e}")).collect();
            println!("mdv: registered {}", list.join(", "));
            println!("  handler  {}", exe.display());
            println!("  scope    HKEY_CURRENT_USER\\Software\\Classes (no administrator needed)");
            println!(
                "  If Windows still opens these with something else, right-click one, \
                 \"Open with\" -> mdv -> \"Always use this app\"."
            );
            0
        }
        Err(e) => {
            eprintln!("mdv: could not register the file associations: {e}");
            1
        }
    }
}

/// Remove what [`register`] wrote.
pub fn unregister(exts: &[String]) -> i32 {
    if !cfg!(target_os = "windows") {
        eprintln!("mdv: file associations are a Windows feature; nothing to do here");
        return 2;
    }

    let ops = unregister_plan(exts, current_default);
    match apply(&ops) {
        Ok(()) => {
            notify_shell();
            let list: Vec<String> = exts.iter().map(|e| format!(".{e}")).collect();
            println!("mdv: removed the associations for {}", list.join(", "));
            0
        }
        Err(e) => {
            eprintln!("mdv: could not remove the file associations: {e}");
            1
        }
    }
}

/// The executable to register: absolute, but not the `\\?\` verbatim form that
/// `canonicalize` would put in a command line.
fn current_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(std::path::absolute(&exe).unwrap_or(exe))
}

/// The argv `reg.exe` gets for one op. Pure, so the mapping is tested rather than
/// trusted: `reg` is the only thing here that cannot be run under test.
pub fn args_for(op: &Op) -> Vec<String> {
    let args: Vec<String> = match op {
        Op::Set { key, name, value } => {
            let mut a = vec!["add".into(), key.clone()];
            match name {
                Some(n) => a.extend(["/v".into(), n.clone()]),
                None => a.push("/ve".into()),
            }
            // The value is one argv element, quotes and %1 included: Explorer passes
            // the file path to exactly this command line
            a.extend(["/d".into(), value.clone(), "/f".into()]);
            a
        }
        Op::Mark { key, name } => [
            "add", key, "/v", name, "/t", "REG_NONE", "/f",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        Op::Delete { key, name } => {
            let mut a = vec!["delete".into(), key.clone()];
            match name {
                Some(n) => a.extend(["/v".into(), n.clone()]),
                None => a.push("/ve".into()),
            }
            a.push("/f".into());
            a
        }
        Op::DeleteKey { key } => vec!["delete".into(), key.clone(), "/f".into()],
    };
    args
}

#[cfg(target_os = "windows")]
fn apply(ops: &[Op]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    for op in ops {
        let out = std::process::Command::new("reg")
            .args(args_for(op))
            // Registry work is silent, so it must not flash a console window either
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| format!("could not run reg.exe: {e}"))?;

        if !out.status.success() {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            // A missing key during --unregister is the desired end state already
            if matches!(op, Op::DeleteKey { .. } | Op::Delete { .. }) {
                continue;
            }
            return Err(detail);
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn apply(_ops: &[Op]) -> Result<(), String> {
    Ok(())
}
/// Read an extension's current default handler, for the unregister guard.
#[cfg(target_os = "windows")]
fn current_default(ext: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;

    let key = format!("HKCU\\Software\\Classes\\.{ext}");
    let out = std::process::Command::new("reg")
        .arg("query")
        .arg(&key)
        .arg("/ve")
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // The line looks like `    (Default)    REG_SZ    mdv.Markdown`
    String::from_utf8_lossy(&out.stdout).lines().find_map(|line| {
        let at = line.find("REG_SZ")?;
        let value = line[at + "REG_SZ".len()..].trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

#[cfg(not(target_os = "windows"))]
fn current_default(_ext: &str) -> Option<String> {
    None
}

/// Tell Explorer the associations changed, so "Open with" is right before the next
/// logon. Declared by hand: one function is not worth a dependency on a bindings crate.
#[cfg(target_os = "windows")]
fn notify_shell() {
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0;

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(
            event: i32,
            flags: u32,
            item1: *const std::ffi::c_void,
            item2: *const std::ffi::c_void,
        );
    }

    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn notify_shell() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_value<'a>(ops: &'a [Op], key: &str, name: Option<&str>) -> Option<&'a str> {
        ops.iter().find_map(|op| match op {
            Op::Set {
                key: k,
                name: n,
                value,
            } if k == key && n.as_deref() == name => Some(value.as_str()),
            _ => None,
        })
    }

    #[test]
    fn extension_lists_are_normalised_and_validated() {
        assert_eq!(parse_exts(None), vec!["md", "markdown"]);
        assert_eq!(
            parse_exts(Some(" MD, .markdown ,md,, ")),
            vec!["md", "markdown"],
            "case folded, dots stripped, duplicates dropped"
        );
        // A typo must not become a registry key with a path separator in its name
        assert_eq!(parse_exts(Some("md,..,a\\b,c/d,")), vec!["md"]);
        assert!(parse_exts(Some(" , ")).is_empty());
    }

    #[test]
    fn the_command_is_quoted_and_takes_the_file() {
        let exe = Path::new(r"C:\Program Files\mdv\mdv.exe");
        let exts = parse_exts(None);
        let ops = register_plan(exe, &exts);
        assert_eq!(
            set_value(
                &ops,
                r"HKCU\Software\Classes\mdv.Markdown\shell\open\command",
                None
            ),
            Some(r#""C:\Program Files\mdv\mdv.exe" "%1""#),
            "a path with spaces must be quoted, and the file is what Explorer passes"
        );
        assert_eq!(
            set_value(&ops, r"HKCU\Software\Classes\mdv.Markdown\DefaultIcon", None),
            Some(r#""C:\Program Files\mdv\mdv.exe",0"#)
        );
        assert_eq!(
            set_value(
                &ops,
                r"HKCU\Software\Classes\Applications\mdv.exe\shell\open\command",
                None
            ),
            Some(r#""C:\Program Files\mdv\mdv.exe" "%1""#)
        );
    }

    #[test]
    fn every_extension_is_offered_and_made_the_default() {
        let exts = parse_exts(Some("md,log"));
        let ops = register_plan(Path::new(r"C:\mdv\mdv.exe"), &exts);

        for ext in ["md", "log"] {
            let list = format!(r"HKCU\Software\Classes\.{ext}\OpenWithProgids");
            assert!(
                ops.iter().any(|op| matches!(
                    op,
                    Op::Mark { key, name } if key == &list && name == PROGID
                )),
                ".{ext} is not offered to Explorer"
            );
            assert_eq!(
                set_value(&ops, &format!(r"HKCU\Software\Classes\.{ext}"), None),
                Some(PROGID),
                ".{ext} default handler"
            );
            assert!(
                ops.iter().any(|op| matches!(
                    op,
                    Op::Mark { key, name } if key.ends_with("SupportedTypes") && name == &format!(".{ext}")
                )),
                "the executable does not claim .{ext}"
            );
        }
    }

    #[test]
    fn reg_gets_the_argv_the_plan_describes() {
        let set = Op::Set {
            key: r"HKCU\Software\Classes\mdv.Markdown\shell\open\command".into(),
            name: None,
            value: r#""C:\mdv\mdv.exe" "%1""#.into(),
        };
        assert_eq!(
            args_for(&set),
            vec![
                "add",
                r"HKCU\Software\Classes\mdv.Markdown\shell\open\command",
                "/ve",
                "/d",
                r#""C:\mdv\mdv.exe" "%1""#,
                "/f"
            ],
            "the command line is one value; it must not be split by its own quotes"
        );

        let mark = Op::Mark {
            key: r"HKCU\Software\Classes\.md\OpenWithProgids".into(),
            name: "mdv.Markdown".into(),
        };
        assert_eq!(
            args_for(&mark),
            vec![
                "add",
                r"HKCU\Software\Classes\.md\OpenWithProgids",
                "/v",
                "mdv.Markdown",
                "/t",
                "REG_NONE",
                "/f"
            ],
            "an empty REG_NONE value is what the Open with list wants"
        );

        let del = Op::Delete {
            key: r"HKCU\Software\Classes\.md".into(),
            name: None,
        };
        assert_eq!(
            args_for(&del),
            vec!["delete", r"HKCU\Software\Classes\.md", "/ve", "/f"]
        );

        let del_key = Op::DeleteKey {
            key: r"HKCU\Software\Classes\mdv.Markdown".into(),
        };
        assert_eq!(
            args_for(&del_key),
            vec!["delete", r"HKCU\Software\Classes\mdv.Markdown", "/f"]
        );
    }
    #[test]
    fn unregister_removes_what_register_wrote_and_nothing_else() {
        let exts = parse_exts(None);
        // md is still ours, markdown was taken over by the user since
        let ops = unregister_plan(&exts, |ext| {
            (ext == "md").then(|| PROGID.to_string())
        });

        assert!(ops.iter().any(|op| matches!(op, Op::DeleteKey { key } if key.ends_with(PROGID))));
        assert!(ops
            .iter()
            .any(|op| matches!(op, Op::DeleteKey { key } if key.ends_with(r"Applications\mdv.exe"))));
        assert!(
            ops.iter().any(|op| matches!(
                op,
                Op::Delete { key, name: Some(n) }
                    if key == r"HKCU\Software\Classes\.md\OpenWithProgids" && n == PROGID
            )),
            "our entry has to leave the Open with list"
        );
        assert!(
            ops.iter().any(|op| matches!(
                op,
                Op::Delete { key, name: None } if key == r"HKCU\Software\Classes\.md"
            )),
            "the default that is still ours is removed"
        );
        assert!(
            !ops.iter().any(|op| matches!(
                op,
                Op::Delete { key, name: None } if key == r"HKCU\Software\Classes\.markdown"
            )),
            "a default the user changed is theirs, not ours to delete"
        );
    }
}
