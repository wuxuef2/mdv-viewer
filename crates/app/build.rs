//! Compile `app.rc` into exe resources, so the icon shows in Explorer, the taskbar and Alt+Tab.
//!
//! No `embed-resource` / `winres` wrapper: they pull in a dependency that needs a C++ compiler
//! (vswhom-sys), and `cl.exe` is not always on PATH. Instead we call the Windows SDK's `rc.exe`
//! to build a `.res` and hand it to link.exe as a link argument: zero third-party dependencies.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    #[cfg(windows)]
    {
        build_windows();
    }
}

#[cfg(windows)]
fn build_windows() {
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") else {
        return;
    };

    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found (Windows SDK); skipping the exe icon");
        return;
    };

    let res = PathBuf::from(&out_dir).join("mdv.res");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg("app.rc")
        .current_dir(&manifest)
        .status();

    match status {
        Ok(s) if s.success() && res.exists() => {
            println!("cargo:rustc-link-arg={}", res.display());
        }
        Ok(s) => println!("cargo:warning=rc.exe failed ({s}); skipping the exe icon"),
        Err(e) => println!("cargo:warning=could not run rc.exe ({e}); skipping the exe icon"),
    }
}

/// Look on PATH first, then scan Windows Kits newest version first.
#[cfg(windows)]
fn find_rc() -> Option<PathBuf> {
    if let Ok(out) = Command::new("rc.exe").arg("/?").output() {
        // If it runs at all it is on PATH; a non-zero exit from /? does not matter
        if out.status.code().is_some() {
            return Some(PathBuf::from("rc.exe"));
        }
    }

    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&kits)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    // Directory names like 10.0.22000.0 sort correctly as plain strings
    dirs.sort();
    dirs.reverse();

    dirs.into_iter()
        .map(|d| d.join("x64").join("rc.exe"))
        .find(|p| p.is_file())
}
