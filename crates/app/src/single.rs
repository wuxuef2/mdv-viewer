//! 单实例转发。
//!
//! 目的：`mdv report.md` 不应该再弹一个新窗口，而应该把报告塞进**已经常驻的那个窗口**，
//! 然后自己安静退出。这样 agent 在收尾时随手一句 `mdv report.md`，报告就出现在你正在看的
//! 阅读器里，切换成本是零。
//!
//! 实现只用标准库：第一个实例在 127.0.0.1 上监听一个随机端口，把端口号写到一个文件里；
//! 后来的实例读到端口号、连上去、把路径发过去、退出。
//! 用 TCP 而不是命名管道，是因为 std 有 TcpListener 而没有 Pipe。
//!
//! 端口文件的位置有多级候选：临时目录不一定可写（受限账户、沙箱、CI），
//! 写不进去就退到本地应用数据目录，再退到当前目录 —— 静默失效比写文件失败更糟。

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAGIC: &str = "mdv-v1";
const ACK: &str = "mdv-ok";

fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "default".to_string())
}

/// 端口文件的候选位置，按优先级排列。
fn candidates() -> Vec<PathBuf> {
    // 显式指定优先（测试与多实例调试用）
    if let Ok(p) = std::env::var("MDV_PORT_FILE") {
        if !p.is_empty() {
            return vec![PathBuf::from(p)];
        }
    }

    let name = format!("mdv-port-{}.txt", user_name());
    let mut out = vec![std::env::temp_dir().join(&name)];

    if let Ok(appdata) = std::env::var("LOCALAPPDATA") {
        out.push(PathBuf::from(appdata).join("mdv").join(&name));
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(".mdv-port"));
    }
    out
}

/// 把端口号写到第一个可写的位置。
fn write_port(port: u16) -> Option<PathBuf> {
    for path in candidates() {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        if std::fs::write(&path, port.to_string()).is_ok() {
            return Some(path);
        }
    }
    None
}

fn try_read(path: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(path).ok()?;
    text.trim().parse::<u16>().ok()
}

/// 尝试把路径交给已运行的实例。成功交接返回 `true`，调用方应当直接退出。
pub fn try_handoff(paths: &[PathBuf]) -> bool {
    for candidate in candidates() {
        // 连不上就试下一个候选（这里的文件可能是陈的）
        if let Some(port) = try_read(&candidate) {
            if handoff_to(port, paths) {
                return true;
            }
        }
    }
    false
}

fn handoff_to(port: u16, paths: &[PathBuf]) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));

    if writeln!(stream, "{MAGIC}").is_err() {
        return false;
    }

    // 握手：确认对端确实是 mdv，而不是碰巧占了这个端口的别的程序
    let Ok(reader_stream) = stream.try_clone() else {
        return false;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut ack = String::new();
    if reader.read_line(&mut ack).is_err() || ack.trim() != ACK {
        return false;
    }

    let payload = paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\t");

    writeln!(stream, "{payload}").is_ok()
}

/// 起本地监听。返回绑定到的端口号。
///
/// `deliver` 在后台线程里被调用，路径列表可能为空（表示「把我叫到前面来」）。
pub fn spawn_server<F>(deliver: F) -> Option<u16>
where
    F: Fn(Vec<PathBuf>) + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();

    let written = write_port(port);
    if written.is_none() {
        // 端口文件写不下去，后来的实例就找不到我们 —— 但监听本身还是可以跑
        eprintln!("单实例端口文件写不进任何候选位置，转发可能失效");
    }

    std::thread::Builder::new()
        .name("mdv-single".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

                let Ok(reader_stream) = stream.try_clone() else {
                    continue;
                };
                let mut reader = BufReader::new(reader_stream);

                let mut hello = String::new();
                if reader.read_line(&mut hello).is_err() || hello.trim() != MAGIC {
                    continue;
                }
                if writeln!(stream, "{ACK}").is_err() {
                    continue;
                }

                let mut payload = String::new();
                if reader.read_line(&mut payload).is_err() {
                    continue;
                }

                let paths: Vec<PathBuf> = payload
                    .trim_end()
                    .split('\t')
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .collect();

                deliver(paths);
            }
        })
        .ok()?;

    Some(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Mutex};

    /// 三个用例共用同一个端口文件，必须串行。
    /// （并行时 Windows 会报「拒绝访问」——另一个句柄正开着这个文件。）
    static LOCK: Mutex<()> = Mutex::new(());

    /// 把端口文件指到当前包里。
    /// 不写系统临时目录，是因为受限账户/沙箱里派生的测试进程未必有那里的写权限。
    fn use_local_port_file() -> std::sync::MutexGuard<'static, ()> {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("mdv-test-port.txt");
        std::env::set_var("MDV_PORT_FILE", &p);
        let _ = std::fs::remove_file(&p);
        g
    }

    #[test]
    fn handoff_roundtrip_delivers_paths() {
        let _g = use_local_port_file();

        let (tx, rx) = mpsc::channel();
        spawn_server(move |paths| {
            let _ = tx.send(paths);
        })
        .expect("应当能起监听");

        let ok = try_handoff(&[PathBuf::from("a.md"), PathBuf::from("b.md")]);
        assert!(ok, "交接应当成功");

        let got = rx.recv_timeout(Duration::from_secs(3)).expect("应当收到路径");
        assert_eq!(got, vec![PathBuf::from("a.md"), PathBuf::from("b.md")]);
    }

    #[test]
    fn handoff_with_no_paths_still_handshakes() {
        let _g = use_local_port_file();

        let (tx, rx) = mpsc::channel();
        spawn_server(move |paths| {
            let _ = tx.send(paths);
        })
        .unwrap();

        assert!(try_handoff(&[]));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn stale_port_file_falls_back_to_primary() {
        let _g = use_local_port_file();

        // 写一个没人监听的端口
        std::fs::write(candidates()[0].clone(), "9").unwrap();
        assert!(!try_handoff(&[PathBuf::from("a.md")]), "连不上就不该交接");
    }

    #[test]
    fn candidate_order_prefers_env_override() {
        let _g = use_local_port_file();
        let c = candidates();
        assert_eq!(c.len(), 1, "指定了 MDV_PORT_FILE 就只用它");
        assert!(c[0].ends_with("mdv-test-port.txt"));
    }
}
