use crate::api::client as monitoring_api_client;
use reqwest::Url;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// Menjaga proses anak `monitoring_api` tetap hidup selama GUI berjalan
/// dan mematikannya secara rapi saat aplikasi ditutup.
pub struct BackendGuard {
    child: Option<Child>,
    spawned_via_cargo: bool,
}

impl Drop for BackendGuard {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let pid = child.id();
        #[cfg(windows)]
        if self.spawned_via_cargo {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.wait();
            return;
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn parse_local_endpoint(base_url: &str) -> Option<(String, u16)> {
    let url = Url::parse(base_url).ok()?;
    let host = url.host_str()?;
    let is_local = matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]");
    if !is_local {
        return None;
    }
    let port = url.port_or_known_default()?;
    Some((host.trim_matches(|c| c == '[' || c == ']').to_string(), port))
}

fn is_port_open(host: &str, port: u16) -> bool {
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            return true;
        }
    }
    false
}

fn latest_mtime(paths: &[&str]) -> Option<SystemTime> {
    paths
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
        .max()
}

fn companion_binary_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = if cfg!(windows) {
        "monitoring_api.exe"
    } else {
        "monitoring_api"
    };
    let candidate = dir.join(name);
    candidate.is_file().then_some(candidate)
}

fn binary_is_fresh(bin_path: &Path) -> bool {
    let Ok(bin_mtime) = std::fs::metadata(bin_path).and_then(|m| m.modified()) else {
        return false;
    };
    let src_files = [
        "src/bin/monitoring_api/main.rs",
        "src/portal/mod.rs",
        "src/core/monitoring_types.rs",
        "Cargo.toml",
    ];
    match latest_mtime(&src_files) {
        Some(src_mtime) => bin_mtime >= src_mtime,
        None => true,
    }
}

/// Menyalakan server lokal `monitoring_api` terlebih dahulu apabila URL API mengarah ke
/// localhost dan port belum aktif. Aplikasi desktop sendiri tidak membaca kredensial `.env`.
pub fn ensure_local_backend_running() -> BackendGuard {
    let base_url = monitoring_api_client::configured_base_url();
    let Some((host, port)) = parse_local_endpoint(&base_url) else {
        return BackendGuard {
            child: None,
            spawned_via_cargo: false,
        };
    };

    if is_port_open(&host, port) {
        println!("[LAUNCHER] Monitoring API sudah aktif di {base_url}");
        return BackendGuard {
            child: None,
            spawned_via_cargo: false,
        };
    }

    let direct_bin = companion_binary_path().filter(|p| binary_is_fresh(p));
    let (mut cmd, spawned_via_cargo, wait_limit) = if let Some(bin) = direct_bin {
        println!("[LAUNCHER] Menjalankan {} ...", bin.display());
        (Command::new(bin), false, Duration::from_secs(5))
    } else if Path::new("Cargo.toml").is_file() {
        println!("[LAUNCHER] Membangun & menjalankan monitoring_api via cargo...");
        let mut c = Command::new("cargo");
        c.args(["run", "--bin", "monitoring_api", "--quiet"]);
        (c, true, Duration::from_secs(90))
    } else {
        eprintln!(
            "[LAUNCHER] Binary monitoring_api tidak ditemukan dan Cargo.toml tidak ada di direktori kerja."
        );
        return BackendGuard {
            child: None,
            spawned_via_cargo: false,
        };
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            eprintln!("[LAUNCHER] Gagal menjalankan monitoring_api: {err}");
            return BackendGuard {
                child: None,
                spawned_via_cargo: false,
            };
        }
    };

    let deadline = Instant::now() + wait_limit;
    while Instant::now() < deadline {
        if is_port_open(&host, port) {
            println!("[LAUNCHER] Monitoring API siap di {base_url}");
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            eprintln!("[LAUNCHER] monitoring_api berhenti lebih awal ({status})");
            return BackendGuard {
                child: None,
                spawned_via_cargo: false,
            };
        }
        thread::sleep(Duration::from_millis(80));
    }

    BackendGuard {
        child: Some(child),
        spawned_via_cargo,
    }
}
