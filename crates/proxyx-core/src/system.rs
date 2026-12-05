//! Operating-system integration: system proxy settings and root-certificate
//! trust. Everything shells out to the platform's own tools, so no extra
//! privileges are baked into the app.

use std::path::Path;
use std::process::Command;

use crate::Error;

fn run(program: &str, args: &[&str]) -> Result<String, Error> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| Error::System(format!("could not run {program}: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout).into_owned()
        } else {
            err.into_owned()
        };
        Err(Error::System(format!("{program} failed: {}", msg.trim())))
    }
}

// ---------------------------------------------------------------- macOS

#[cfg(target_os = "macos")]
fn services() -> Result<Vec<String>, Error> {
    let out = run("networksetup", &["-listallnetworkservices"])?;
    Ok(out
        .lines()
        .skip(1)
        .filter(|l| !l.starts_with('*') && !l.trim().is_empty())
        .map(str::to_owned)
        .collect())
}

/// One proxy slot of a network service as it was before ProxyX changed it.
#[cfg(target_os = "macos")]
struct Saved {
    service: String,
    /// "web" or "secureweb".
    kind: &'static str,
    enabled: bool,
    server: String,
    port: String,
}

#[cfg(target_os = "macos")]
static SAVED: std::sync::Mutex<Vec<Saved>> = std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
fn read_proxy(service: &str, kind: &'static str) -> Option<Saved> {
    let out = run("networksetup", &[&format!("-get{kind}proxy"), service]).ok()?;
    let get = |key: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    };
    Some(Saved {
        service: service.to_owned(),
        kind,
        enabled: get("Enabled:") == "Yes",
        server: get("Server:"),
        port: get("Port:"),
    })
}

/// Point every network service at the proxy (`Some(port)`), or put back what
/// was there before (`None`).
#[cfg(target_os = "macos")]
pub fn set_system_proxy(port: Option<u16>) -> Result<(), Error> {
    let mut saved = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let mut last_err = None;
    let mut ok = false;
    match port {
        Some(port) => {
            let port = port.to_string();
            for svc in services()? {
                for kind in ["web", "secureweb"] {
                    // Remember the user's own setting once, not our own.
                    let known = saved.iter().any(|s| s.service == svc && s.kind == kind);
                    if !known && let Some(prev) = read_proxy(&svc, kind) {
                        saved.push(prev);
                    }
                    match run("networksetup", &[&format!("-set{kind}proxy"), &svc, "127.0.0.1", &port]) {
                        Ok(_) => ok = true,
                        Err(e) => last_err = Some(e),
                    }
                }
            }
        }
        None if saved.is_empty() => {
            // Nothing remembered (for example after a crash): just switch off.
            for svc in services()? {
                for kind in ["web", "secureweb"] {
                    match run("networksetup", &[&format!("-set{kind}proxystate"), &svc, "off"]) {
                        Ok(_) => ok = true,
                        Err(e) => last_err = Some(e),
                    }
                }
            }
        }
        None => {
            for prev in saved.drain(..) {
                let mut result = Ok(String::new());
                if !prev.server.is_empty() && prev.port != "0" && !prev.port.is_empty() {
                    result = run(
                        "networksetup",
                        &[&format!("-set{}proxy", prev.kind), &prev.service, &prev.server, &prev.port],
                    );
                }
                let state = if prev.enabled { "on" } else { "off" };
                let result = result.and_then(|_| {
                    run("networksetup", &[&format!("-set{}proxystate", prev.kind), &prev.service, state])
                });
                match result {
                    Ok(_) => ok = true,
                    Err(e) => last_err = Some(e),
                }
            }
        }
    }
    if ok { Ok(()) } else { Err(last_err.unwrap_or_else(|| Error::System("no network services found".into()))) }
}

/// True when any network service points its HTTP proxy at `port` on loopback.
#[cfg(target_os = "macos")]
pub fn system_proxy_enabled(port: u16) -> bool {
    let Ok(services) = services() else { return false };
    services.iter().any(|svc| {
        run("networksetup", &["-getwebproxy", svc]).is_ok_and(|out| {
            let get = |key: &str| {
                out.lines()
                    .find_map(|l| l.strip_prefix(key))
                    .map(|v| v.trim().to_owned())
                    .unwrap_or_default()
            };
            get("Enabled:") == "Yes" && get("Server:") == "127.0.0.1" && get("Port:") == port.to_string()
        })
    })
}

#[cfg(target_os = "macos")]
pub fn cert_trusted(cert: &Path) -> bool {
    Command::new("security")
        .args(["verify-cert", "-c"])
        .arg(cert)
        .args(["-p", "ssl"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Add the root certificate to the login keychain as trusted for TLS. macOS
/// asks the user to confirm with their password or Touch ID.
#[cfg(target_os = "macos")]
pub fn trust_cert(cert: &Path) -> Result<(), Error> {
    let home = std::env::var("HOME").map_err(|_| Error::System("HOME is not set".into()))?;
    let keychain = format!("{home}/Library/Keychains/login.keychain-db");
    let cert = cert.to_string_lossy();
    run(
        "security",
        &["add-trusted-cert", "-r", "trustRoot", "-p", "ssl", "-k", &keychain, &cert],
    )
    .map(|_| ())
}

// -------------------------------------------------------------- Windows

#[cfg(target_os = "windows")]
const INET_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";

#[cfg(target_os = "windows")]
pub fn set_system_proxy(port: Option<u16>) -> Result<(), Error> {
    match port {
        Some(port) => {
            let server = format!("127.0.0.1:{port}");
            run("reg", &["add", INET_KEY, "/v", "ProxyServer", "/t", "REG_SZ", "/d", &server, "/f"])?;
            run("reg", &["add", INET_KEY, "/v", "ProxyOverride", "/t", "REG_SZ", "/d", "<local>", "/f"])?;
            run("reg", &["add", INET_KEY, "/v", "ProxyEnable", "/t", "REG_DWORD", "/d", "1", "/f"])?;
        }
        None => {
            run("reg", &["add", INET_KEY, "/v", "ProxyEnable", "/t", "REG_DWORD", "/d", "0", "/f"])?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn system_proxy_enabled(port: u16) -> bool {
    let enabled = run("reg", &["query", INET_KEY, "/v", "ProxyEnable"]).is_ok_and(|o| o.contains("0x1"));
    let server = run("reg", &["query", INET_KEY, "/v", "ProxyServer"])
        .is_ok_and(|o| o.contains(&format!("127.0.0.1:{port}")));
    enabled && server
}

#[cfg(target_os = "windows")]
pub fn cert_trusted(_cert: &Path) -> bool {
    run("certutil", &["-user", "-store", "Root", "ProxyX Root CA"]).is_ok()
}

#[cfg(target_os = "windows")]
pub fn trust_cert(cert: &Path) -> Result<(), Error> {
    run("certutil", &["-user", "-addstore", "Root", &cert.to_string_lossy()]).map(|_| ())
}

// ---------------------------------------------------------------- Linux

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_system_proxy(port: Option<u16>) -> Result<(), Error> {
    match port {
        Some(port) => {
            let port = port.to_string();
            for scheme in ["http", "https"] {
                let schema = format!("org.gnome.system.proxy.{scheme}");
                run("gsettings", &["set", &schema, "host", "127.0.0.1"])?;
                run("gsettings", &["set", &schema, "port", &port])?;
            }
            run("gsettings", &["set", "org.gnome.system.proxy", "mode", "manual"])?;
        }
        None => {
            run("gsettings", &["set", "org.gnome.system.proxy", "mode", "none"])?;
        }
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn system_proxy_enabled(port: u16) -> bool {
    let mode = run("gsettings", &["get", "org.gnome.system.proxy", "mode"]).unwrap_or_default();
    let p = run("gsettings", &["get", "org.gnome.system.proxy.http", "port"]).unwrap_or_default();
    mode.contains("manual") && p.trim() == port.to_string()
}

#[cfg(all(unix, not(target_os = "macos")))]
const LINUX_TRUST_PATH: &str = "/usr/local/share/ca-certificates/proxyx-ca.crt";

#[cfg(all(unix, not(target_os = "macos")))]
pub fn cert_trusted(_cert: &Path) -> bool {
    Path::new(LINUX_TRUST_PATH).exists()
}

/// Installs into the system store through `pkexec`, which shows the desktop's
/// own authentication prompt.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn trust_cert(cert: &Path) -> Result<(), Error> {
    let cert = cert.to_string_lossy();
    run("pkexec", &["install", "-m", "644", &cert, LINUX_TRUST_PATH])?;
    run("pkexec", &["update-ca-certificates"]).map(|_| ())
}
