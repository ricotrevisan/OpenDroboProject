//! `opendrobo-daemon` — headless Rust HTTP/JSON daemon serving live `OBR1`/`OBR2` pools
//! and strictly read-only physical Drobo DAS telemetry (`SG_IO` Mode Page `0x3A`).

use std::io::Read;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use opendrobo_daemon::{
    LiveBenchManager, MockDrobo5dTransport, PhysicalDrobo5dProvider, default_sandbox_dir,
    discover_linux_drobo_sg, serve_blocking,
};

fn usage() -> ! {
    eprintln!(
        "opendrobo-daemon — remote OpenDrobo storage & read-only Drobo 5D daemon\n\n\
         USAGE:\n\
         \topendrobo-daemon [--bind 127.0.0.1:9085] [--token SECRET | --token-file PATH] [--workspace DIR] [--reset]\n\
         \topendrobo-daemon --bind <tailscale-ip>:9085 --token SECRET --discover-das [--no-sandbox]\n\
         \topendrobo-daemon --bind <tailscale-ip>:9085 --token SECRET --drobo-sg /dev/sg2 [--no-sandbox]\n\
         \topendrobo-daemon --bind 127.0.0.1:9085 --demo-5d\n\n\
         SAFETY:\n\
         \t- Physical Drobo DAS providers open /dev/sg* strictly O_RDONLY and compile ZERO write/reset opcodes.\n\
         \t- Defaults to loopback 127.0.0.1:9085; non-loopback binds require --token, --token-file or OPENDROBO_TOKEN.\n\
         \t- Wildcard binds (0.0.0.0 / ::) are rejected unless --allow-wildcard-bind is explicitly passed."
    );
    std::process::exit(2);
}

// Match the desktop's token limit. Read one extra byte beyond a possible CRLF
// so oversized inputs are rejected rather than silently truncated.
fn read_token(path: &std::path::Path) -> std::io::Result<String> {
    use std::os::unix::fs::PermissionsExt;

    let file = std::fs::File::open(path)?;
    // systemd can use an ACL on its private credential copy (mode 0440).
    let managed = std::env::var_os("CREDENTIALS_DIRECTORY")
        .is_some_and(|dir| path.parent() == Some(std::path::Path::new(&dir)));
    if !managed && file.metadata()?.permissions().mode() & 0o077 != 0 {
        eprintln!("Warning: --token-file allows group or other access; use mode 0600");
    }
    let mut text = String::new();
    file.take(4099).read_to_string(&mut text)?;
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    if text.is_empty()
        || text.len() > 4096
        || text.trim() != text
        || text.chars().any(char::is_control)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "expected one nonempty token of at most 4096 bytes",
        ));
    }
    Ok(text)
}

fn main() {
    let mut bind = "127.0.0.1:9085".to_string();
    let mut token = std::env::var("OPENDROBO_TOKEN")
        .ok()
        .filter(|s| !s.is_empty());
    let mut token_file = None;
    let mut workspace = default_sandbox_dir("daemon");
    let mut reset = false;
    let mut open_disks: Vec<PathBuf> = Vec::new();
    let mut drobo_sgs: Vec<PathBuf> = Vec::new();
    let mut discover_das = false;
    let mut demo_5d = false;
    let mut no_sandbox = false;
    let mut read_only = false;
    let mut allow_unauth = false;
    let mut allow_wildcard = false;

    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) => (f.to_string(), Some(v.to_string())),
            None => (arg, None),
        };
        let mut value = || inline.clone().or_else(|| argv.next()).unwrap_or_default();
        match flag.as_str() {
            "--bind" | "-b" => bind = value(),
            "--token" | "-t" => token = Some(value()).filter(|s| !s.is_empty()),
            "--token-file" => token_file = Some(PathBuf::from(value())),
            "--workspace" | "-w" => workspace = PathBuf::from(value()),
            "--reset" => reset = true,
            "--open" => open_disks.push(PathBuf::from(value())),
            "--drobo-sg" => drobo_sgs.push(PathBuf::from(value())),
            "--discover-das" => discover_das = true,
            "--demo-5d" => demo_5d = true,
            "--no-sandbox" => no_sandbox = true,
            "--read-only" => read_only = true,
            "--allow-unauthenticated" => allow_unauth = true,
            "--allow-wildcard-bind" => allow_wildcard = true,
            "--help" | "-h" => usage(),
            other => {
                eprintln!("unknown argument: {other}");
                usage();
            }
        }
    }

    if let Some(path) = token_file {
        if token.is_some() {
            eprintln!("Use --token-file without --token or OPENDROBO_TOKEN");
            std::process::exit(2);
        }
        token = Some(read_token(&path).unwrap_or_else(|err| {
            eprintln!("Invalid --token-file: {err}");
            std::process::exit(2);
        }));
    }

    let parsed: SocketAddr = bind.parse().unwrap_or_else(|e| {
        eprintln!("Invalid --bind address '{bind}': {e}");
        std::process::exit(2);
    });
    let canonical_ip = parsed.ip().to_canonical();
    if canonical_ip.is_unspecified() && !allow_wildcard {
        eprintln!(
            "Refusing wildcard bind '{bind}'. Bind specifically to 127.0.0.1 or your Tailscale IP (or pass --allow-wildcard-bind)."
        );
        std::process::exit(2);
    }
    if !canonical_ip.is_loopback() && token.is_none() && !allow_unauth {
        eprintln!(
            "Refusing non-loopback bind '{bind}' without a bearer token. Pass --token-file <path>, --token <secret> or set OPENDROBO_TOKEN."
        );
        std::process::exit(2);
    }

    let mut mgr = if !open_disks.is_empty() {
        LiveBenchManager::open_custom_disks(&open_disks, read_only).unwrap_or_else(|e| {
            eprintln!("error: failed to open OBR1/OBR2 disk images: {e}");
            std::process::exit(1);
        })
    } else if no_sandbox {
        LiveBenchManager::empty()
    } else {
        LiveBenchManager::open_sandbox(&workspace, reset).unwrap_or_else(|e| {
            eprintln!("error: failed to initialize OBR1/OBR2 sandbox: {e}");
            std::process::exit(1);
        })
    };

    if demo_5d {
        eprintln!("Attaching offline synthetic Drobo 5D Mode Page 0x3A responder (read-only)");
        mgr.attach_physical_5d(PhysicalDrobo5dProvider::new(Box::new(
            MockDrobo5dTransport::sample_5d(),
        )));
    }

    if discover_das {
        let found = discover_linux_drobo_sg();
        if found.is_empty() {
            eprintln!("--discover-das: no Drobo /dev/sg* devices found in /sys/class/scsi_generic");
        }
        for dev in found {
            if !dev.readable {
                eprintln!(
                    "--discover-das: found {} ({} {}) but current user lacks O_RDONLY permission (add user to disk/sg udev rule or check permissions)",
                    dev.path.display(),
                    dev.vendor,
                    dev.model
                );
                continue;
            }
            drobo_sgs.push(dev.path);
        }
    }

    #[cfg(target_os = "linux")]
    for sg_path in drobo_sgs {
        match opendrobo_daemon::LinuxSgIoReadOnly::new(&sg_path) {
            Ok(transport) => {
                eprintln!(
                    "Attached physical Drobo DAS {} strictly O_RDONLY (SG_IO INQUIRY + Mode Sense 0x3A)",
                    sg_path.display()
                );
                mgr.attach_physical_5d(PhysicalDrobo5dProvider::new(Box::new(transport)));
            }
            Err(err) => {
                eprintln!(
                    "Failed to open {} strictly O_RDONLY: {err}",
                    sg_path.display()
                );
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    if !drobo_sgs.is_empty() {
        eprintln!("--drobo-sg is supported on Linux hosts only.");
    }

    if mgr.pools.is_empty() {
        eprintln!(
            "No pools or physical Drobo devices attached! Remove --no-sandbox or pass --drobo-sg / --demo-5d."
        );
        std::process::exit(1);
    }

    let host = mgr.host.clone();
    let pool_count = mgr.pools.len();
    let auth_state = if token.is_some() {
        "bearer token enabled"
    } else {
        "no token (loopback)"
    };
    eprintln!(
        "opendrobo-daemon listening on http://{bind} (host={host}, pools={pool_count}, {auth_state})"
    );
    eprintln!(
        "Connect from Mac: cargo run -p opendrobo-app -- --remote http://{bind}{}",
        if token.is_some() {
            " --token <token>"
        } else {
            ""
        }
    );

    if let Err(e) = serve_blocking(&bind, Arc::new(Mutex::new(mgr)), token) {
        eprintln!("error: daemon server failed: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::read_token;

    #[test]
    fn token_file_accepts_one_line_and_never_truncates() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("token");
        assert_eq!(
            read_token(&path).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        for suffix in ["", "\n", "\r\n"] {
            let token = "a".repeat(4096);
            std::fs::write(&path, format!("{token}{suffix}")).unwrap();
            assert_eq!(read_token(&path).unwrap(), token);
        }
        for bad in [
            "",
            "\n",
            " token",
            "token ",
            "x\ny",
            "x\r",
            "x\0y",
            "x\n\n",
            &"x".repeat(4097),
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(read_token(&path).is_err());
        }
        std::fs::write(&path, [0xff]).unwrap();
        assert!(read_token(&path).is_err());
    }
}
