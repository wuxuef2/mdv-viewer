//! Single-instance forwarding.
//!
//! Goal: `mdv report.md` should not pop another window. It should push the report into the
//! **already-resident window** and exit quietly. Then `mdv report.md` at the end of an agent
//! run drops the report into the reader you are looking at, at zero switching cost.
//!
//! Standard library only: the first instance listens on a random port on 127.0.0.1 and writes
//! the port number to a file; later instances read it, connect, send paths and exit.
//! TCP rather than a named pipe, because std has TcpListener and no Pipe.
//!
//! The port file has several candidate locations: temp may not be writable (restricted account,
//! sandbox, CI), so we fall back to local app data and then the current directory, because silent failure is worse.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAGIC: &str = "mdv-v1";
const ACK: &str = "mdv-ok";

fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "default".to_string())
}

/// Candidate locations for the port file, in priority order.
fn candidates() -> Vec<PathBuf> {
    // An explicit override wins (tests, multi-instance debugging)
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

/// Write the port number to the first writable location.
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

/// Try to hand the paths to a running instance. `true` means the caller should exit.
pub fn try_handoff(paths: &[PathBuf]) -> bool {
    for candidate in candidates() {
        // Move to the next candidate when a connection fails (this file may be stale)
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

    // Handshake: make sure the peer is mdv, not some other program that grabbed the port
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

/// Start the local listener. Returns the bound port.
///
/// `deliver` runs on a background thread; an empty path list means "bring me forward".
pub fn spawn_server<F>(deliver: F) -> Option<u16>
where
    F: Fn(Vec<PathBuf>) + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();

    let written = write_port(port);
    if written.is_none() {
        // Without a port file later instances cannot find us, but the listener itself still runs
        eprintln!("single-instance: no writable port file, forwarding may not work");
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

    /// These tests share one port file, so they must run serially.
    /// (In parallel Windows reports access denied, because another handle has the file open.)
    static LOCK: Mutex<()> = Mutex::new(());

    /// Point the port file into this crate's directory.
    /// Not the system temp directory: a sandboxed or restricted test process may not write there.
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
        .expect("should be able to listen");

        let ok = try_handoff(&[PathBuf::from("a.md"), PathBuf::from("b.md")]);
        assert!(ok, "handoff should succeed");

        let got = rx.recv_timeout(Duration::from_secs(3)).expect("should receive the paths");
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

        // A port nobody is listening on
        std::fs::write(candidates()[0].clone(), "9").unwrap();
        assert!(!try_handoff(&[PathBuf::from("a.md")]), "no connection means no handoff");
    }

    #[test]
    fn candidate_order_prefers_env_override() {
        let _g = use_local_port_file();
        let c = candidates();
        assert_eq!(c.len(), 1, "MDV_PORT_FILE is the only candidate once set");
        assert!(c[0].ends_with("mdv-test-port.txt"));
    }
}
