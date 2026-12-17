// Privileged helper service for the HP 14s battery care desktop UI.
// Listens on a Unix socket (/run/hp14s-batcare/control.sock) and performs the
// root-only operations: writing config, charge_behaviour, full-once marker,
// and restarting the daemon. No network listener is used.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::Command;
use std::thread;

const CONFIG_PATH: &str = "/etc/hp14s-batcare.conf";
const MARKER_PATH: &str = "/run/hp14s-batcare/full-charge-once";
const SOCKET_PATH: &str = "/run/hp14s-batcare/control.sock";
const VALID_BEHAVIOURS: [&str; 3] = ["auto", "inhibit-charge", "force-discharge"];

#[derive(Clone)]
struct Config {
    battery: String,
    ac_supply: String,
    stop: i32,
    resume: i32,
    poll: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            battery: "BAT0".into(),
            ac_supply: "AC".into(),
            stop: 80,
            resume: 40,
            poll: 30,
        }
    }
}

fn load_config() -> Config {
    let mut cfg = Config::default();
    let Ok(text) = fs::read_to_string(CONFIG_PATH) else {
        return cfg;
    };
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        match key {
            "BATTERY" if !value.is_empty() => cfg.battery = value.to_string(),
            "AC_SUPPLY" if !value.is_empty() => cfg.ac_supply = value.to_string(),
            "STOP_PERCENT" => {
                if let Ok(v) = value.parse() {
                    cfg.stop = v;
                }
            }
            "RESUME_PERCENT" => {
                if let Ok(v) = value.parse() {
                    cfg.resume = v;
                }
            }
            "POLL_SECONDS" => {
                if let Ok(v) = value.parse() {
                    cfg.poll = v;
                }
            }
            _ => {}
        }
    }
    cfg
}

fn write_config(cfg: &Config) -> Result<(), String> {
    let body = format!(
        "# hp14s-batcare — HP 14s-dk1122au battery charge limit\n\
         # Edit dari aplikasi desktop Battery Care HP 14s\n\
         BATTERY={}\n\
         AC_SUPPLY={}\n\
         STOP_PERCENT={}\n\
         RESUME_PERCENT={}\n\
         POLL_SECONDS={}\n",
        cfg.battery, cfg.ac_supply, cfg.stop, cfg.resume, cfg.poll
    );
    fs::write(CONFIG_PATH, body).map_err(|e| format!("gagal menulis konfigurasi: {e}"))
}

fn parse_current_behaviour(text: &str) -> Option<String> {
    if let (Some(a), Some(b)) = (text.find('['), text.find(']')) {
        if b > a {
            return Some(text[a + 1..b].to_string());
        }
    }
    let token = text.trim();
    if token.is_empty() || token.contains(char::is_whitespace) {
        None
    } else {
        Some(token.to_string())
    }
}

fn write_behaviour(cfg: &Config, value: &str) -> Result<(), String> {
    if !VALID_BEHAVIOURS.contains(&value) {
        return Err("nilai charge_behaviour tidak valid".into());
    }
    let path = format!(
        "/sys/class/power_supply/{}/charge_behaviour",
        cfg.battery
    );
    if !Path::new(&path).exists() {
        return Err("charge_behaviour tidak tersedia (modul hp-wmi yang sudah dipatch belum dimuat?)".into());
    }
    fs::write(&path, format!("{value}\n"))
        .map_err(|e| format!("gagal menulis charge_behaviour: {e}"))?;
    let readback = fs::read_to_string(&path).unwrap_or_default();
    let actual = parse_current_behaviour(&readback);
    if actual.as_deref() != Some(value) {
        return Err(format!(
            "gagal menulis charge_behaviour (readback: {})",
            actual.unwrap_or_else(|| "tidak diketahui".into())
        ));
    }
    Ok(())
}

fn restart_daemon() -> Result<(), String> {
    let out = Command::new("systemctl")
        .args(["restart", "hp14s-batcare.service"])
        .output()
        .map_err(|e| format!("gagal menjalankan systemctl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "gagal restart hp14s-batcare.service".into()
        } else {
            format!("gagal restart hp14s-batcare.service: {err}")
        });
    }
    Ok(())
}

fn remove_marker() {
    let _ = fs::remove_file(MARKER_PATH);
}

fn write_marker() -> Result<(), String> {
    if let Some(parent) = Path::new(MARKER_PATH).parent() {
        fs::create_dir_all(parent).map_err(|e| format!("gagal membuat folder runtime: {e}"))?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    fs::write(MARKER_PATH, format!("{now}\n"))
        .map_err(|e| format!("gagal membuat marker full-charge: {e}"))
}

fn parse_i32(value: Option<&str>, name: &str) -> Result<i32, String> {
    let raw = value.ok_or_else(|| format!("field {name} wajib diisi"))?;
    raw.parse::<i32>()
        .map_err(|_| format!("field {name} harus angka"))
}

fn handle_command(line: &str) -> Result<String, String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let Some(&cmd) = parts.first() else {
        return Err("perintah kosong".into());
    };
    match cmd {
        "PING" => Ok("pong".into()),
        "SET_CONFIG" => {
            let stop = parse_i32(parts.get(1).copied(), "stop_percent")?;
            let resume = parse_i32(parts.get(2).copied(), "resume_percent")?;
            let poll = parse_i32(parts.get(3).copied(), "poll_seconds")?;
            if !(1..=100).contains(&stop) {
                return Err("Stop charge harus 1..100".into());
            }
            if !(1..=99).contains(&resume) {
                return Err("Resume charge harus 1..99".into());
            }
            if !(5..=3600).contains(&poll) {
                return Err("Interval cek harus 5..3600 detik".into());
            }
            if resume >= stop {
                return Err("Resume charge harus lebih kecil dari Stop charge".into());
            }
            let mut cfg = load_config();
            cfg.stop = stop;
            cfg.resume = resume;
            cfg.poll = poll;
            write_config(&cfg)?;
            remove_marker();
            restart_daemon()?;
            Ok(format!(
                "Pengaturan disimpan: Stop charge {stop}% / Resume charge {resume}% / cek tiap {poll} detik"
            ))
        }
        "SET_BEHAVIOUR" => {
            let value = parts.get(1).copied().unwrap_or("");
            if !VALID_BEHAVIOURS.contains(&value) {
                return Err("behaviour harus auto, inhibit-charge, atau force-discharge".into());
            }
            let cfg = load_config();
            remove_marker();
            write_behaviour(&cfg, value)?;
            let label = match value {
                "auto" => "Auto",
                "inhibit-charge" => "Stop Charge",
                "force-discharge" => "Force Discharge",
                _ => value,
            };
            Ok(format!("Mode diubah ke {label}"))
        }
        "PRESET" => {
            let preset = parts.get(1).copied().unwrap_or("");
            let mut cfg = load_config();
            match preset {
                "care" => {
                    cfg.stop = 80;
                    cfg.resume = 40;
                    cfg.poll = 30;
                    write_config(&cfg)?;
                    remove_marker();
                    restart_daemon()?;
                    Ok("Preset Battery Care 80/40 aktif".into())
                }
                "balanced" => {
                    cfg.stop = 80;
                    cfg.resume = 75;
                    cfg.poll = 30;
                    write_config(&cfg)?;
                    remove_marker();
                    restart_daemon()?;
                    Ok("Preset Seimbang 80/75 aktif".into())
                }
                "full_once" => {
                    write_marker()?;
                    if let Err(err) = write_behaviour(&cfg, "auto") {
                        remove_marker();
                        return Err(err);
                    }
                    Ok("Mode isi penuh 100% aktif — otomatis balik ke batas normal setelah 100%".into())
                }
                "cancel_full" => {
                    remove_marker();
                    restart_daemon()?;
                    Ok("Mode isi penuh dibatalkan; batas normal dipakai lagi".into())
                }
                _ => Err("preset tidak dikenal".into()),
            }
        }
        _ => Err(format!("perintah tidak dikenal: {cmd}")),
    }
}

fn handle_client(mut stream: UnixStream) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let line = line.trim();
    if line.is_empty() {
        return;
    }
    let response = match handle_command(line) {
        Ok(msg) => format!("OK {msg}\n"),
        Err(err) => format!("ERR {err}\n"),
    };
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn main() {
    let _ = fs::remove_file(SOCKET_PATH);
    let listener = match UnixListener::bind(SOCKET_PATH) {
        Ok(l) => l,
        Err(err) => {
            eprintln!("hp14s-batcare-agent: cannot bind {SOCKET_PATH}: {err}");
            std::process::exit(1);
        }
    };
    let _ = fs::set_permissions(SOCKET_PATH, fs::Permissions::from_mode(0o660));

    if let Ok(group) = env::var("HP14S_SOCKET_GROUP") {
        let group = group.trim();
        if !group.is_empty() {
            let status = Command::new("chown")
                .arg(format!("root:{group}"))
                .arg(SOCKET_PATH)
                .status();
            if !matches!(status, Ok(s) if s.success()) {
                eprintln!(
                    "hp14s-batcare-agent: chown root:{group} failed, falling back to 0666 socket"
                );
                let _ = fs::set_permissions(SOCKET_PATH, fs::Permissions::from_mode(0o666));
            }
        } else {
            let _ = fs::set_permissions(SOCKET_PATH, fs::Permissions::from_mode(0o666));
        }
    } else {
        let _ = fs::set_permissions(SOCKET_PATH, fs::Permissions::from_mode(0o666));
    }

    println!("hp14s-batcare-agent listening on {SOCKET_PATH}");
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                thread::spawn(move || handle_client(stream));
            }
            Err(err) => {
                eprintln!("hp14s-batcare-agent: accept error: {err}");
                thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
}
