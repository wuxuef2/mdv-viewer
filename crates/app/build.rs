//! 把 `app.rc` 编成 exe 资源，让图标出现在资源管理器、任务栏和 Alt+Tab 里。
//!
//! 不用 `embed-resource` / `winres` 这类封装：它们会拖进需要 C++ 编译器的依赖
//! （vswhom-sys），而 `cl.exe` 不一定在 PATH 上。这里直接调 Windows SDK 的 `rc.exe`
//! 编出 `.res`，再用链接参数交给 link.exe —— 零第三方依赖。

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
        println!("cargo:warning=找不到 rc.exe（Windows SDK），跳过 exe 图标");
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
        Ok(s) => println!("cargo:warning=rc.exe 失败（{s}），跳过 exe 图标"),
        Err(e) => println!("cargo:warning=无法运行 rc.exe（{e}），跳过 exe 图标"),
    }
}

/// 先找 PATH，再按版本倒序扫 Windows Kits。
#[cfg(windows)]
fn find_rc() -> Option<PathBuf> {
    if let Ok(out) = Command::new("rc.exe").arg("/?").output() {
        // 能被执行到就说明 PATH 里有；/？ 返回非零也无所谓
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
    // 版本号目录名可直接字符串倒序比较（形如 10.0.22000.0）
    dirs.sort();
    dirs.reverse();

    dirs.into_iter()
        .map(|d| d.join("x64").join("rc.exe"))
        .find(|p| p.is_file())
}
