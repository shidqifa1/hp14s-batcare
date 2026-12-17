// Native GTK4 desktop app for HP 14s battery charge limiting.
// Reads battery/config status directly from sysfs + config and talks to the
// privileged hp14s-batcare-agent over a local Unix socket for changes.

use gtk::prelude::*;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Grid, HeaderBar,
    InfoBar, Label, MessageDialog, MessageType, Orientation, ProgressBar, ResponseType,
    ScrolledWindow, SpinButton, TextView, WrapMode,
};
use std::cell::RefCell;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "id.shidqifa.Hp14sBatteryCare";
const CONFIG_PATH: &str = "/etc/hp14s-batcare.conf";
const MARKER_PATH: &str = "/run/hp14s-batcare/full-charge-once";
const SOCKET_PATH: &str = "/run/hp14s-batcare/control.sock";
const FAN_SOCKET_PATH: &str = "/run/hp14s-fan/control.sock";

const CSS: &str = r#"
.card {
  background-color: rgba(127, 127, 127, 0.10);
  border: 1px solid rgba(127, 127, 127, 0.22);
  border-radius: 16px;
  padding: 18px;
}
.section-title { font-weight: 700; font-size: 1.05rem; }
.battery-percent { font-size: 64px; font-weight: 800; }
.health-percent { font-size: 42px; font-weight: 800; }
.fan-rpm { font-size: 42px; font-weight: 800; }
.stat-label { font-size: 0.72rem; font-weight: 700; opacity: 0.62; }
.stat-value { font-size: 1.02rem; font-weight: 700; }
.badge {
  border-radius: 999px;
  padding: 5px 11px;
  font-size: 0.80rem;
  font-weight: 650;
  background-color: rgba(127, 127, 127, 0.16);
}
.badge.ok { color: #26a269; background-color: rgba(38, 162, 105, 0.16); }
.badge.warn { color: #e5a50a; background-color: rgba(229, 165, 10, 0.18); }
.badge.bad { color: #e01b24; background-color: rgba(224, 27, 36, 0.16); }
.status-charging { color: #26a269; }
.status-discharging { color: #e5a50a; }
.status-idle { color: #3584e4; }
.full-banner {
  background-color: rgba(229, 165, 10, 0.18);
  border: 1px solid rgba(229, 165, 10, 0.50);
  border-radius: 10px;
  padding: 10px 12px;
}
.log-view { font-family: monospace; font-size: 0.82rem; }
.log-scroll {
  background-color: rgba(0, 0, 0, 0.16);
  border-radius: 10px;
  padding: 8px;
}
.hint { font-size: 0.82rem; opacity: 0.68; }
.manual-title { font-size: 0.78rem; font-weight: 700; opacity: 0.68; }
"#;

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

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_i64(path: &str) -> Option<i64> {
    read_trim(path)?.parse().ok()
}

fn read_i32(path: &str) -> Option<i32> {
    read_trim(path)?.parse().ok()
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

fn daemon_is_active() -> bool {
    Command::new("systemctl")
        .args(["is-active", "hp14s-batcare.service"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
        .unwrap_or(false)
}

fn module_is_loaded() -> bool {
    fs::read_to_string("/proc/modules")
        .map(|s| {
            s.lines()
                .any(|line| line.split_whitespace().next() == Some("hp_wmi"))
        })
        .unwrap_or(false)
}

fn recent_logs() -> String {
    let output = Command::new("journalctl")
        .args([
            "-u",
            "hp14s-batcare.service",
            "-n",
            "18",
            "--no-pager",
            "-o",
            "cat",
        ])
        .output();
    match output {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            if lines.is_empty() {
                "(belum ada log)".into()
            } else {
                lines.join("\n")
            }
        }
        _ => "(log tidak tersedia)".into(),
    }
}

#[derive(Clone)]
struct Ui {
    window: ApplicationWindow,
    cap_label: Label,
    status_label: Label,
    progress: ProgressBar,
    stat_now: Label,
    stat_full: Label,
    stat_voltage: Label,
    stat_health: Label,
    health_value: Label,
    health_status: Label,
    health_design: Label,
    health_full_now: Label,
    health_cycles: Label,
    health_tech: Label,
    behaviour_label: Label,
    ac_badge: Label,
    daemon_badge: Label,
    module_badge: Label,
    fan_service_badge: Label,
    fan_mode_badge: Label,
    fan_rpm_label: Label,
    fan_true_label: Label,
    fan_tz0_label: Label,
    fan_rdb_label: Label,
    fan_level_label: Label,
    fan_auto_btn: Button,
    fan_boost_btn: Button,
    fan_max_btn: Button,
    update_label: Label,
    full_banner: Label,
    full_btn: Button,
    cancel_full_btn: Button,
    stop_spin: SpinButton,
    resume_spin: SpinButton,
    poll_spin: SpinButton,
    logs_view: TextView,
    info_bar: InfoBar,
    info_label: Label,
}

fn set_badge(label: &Label, text: &str, kind: &str) {
    label.set_text(text);
    for class in ["ok", "warn", "bad"] {
        label.remove_css_class(class);
    }
    if !kind.is_empty() {
        label.add_css_class(kind);
    }
}

fn notify(ui: &Ui, text: &str, is_error: bool) {
    ui.info_label.set_text(text);
    ui.info_bar
        .set_message_type(if is_error { MessageType::Error } else { MessageType::Info });
    ui.info_bar.set_revealed(true);
    let bar = ui.info_bar.clone();
    gtk::glib::timeout_add_seconds_local_once(6, move || {
        bar.set_revealed(false);
    });
}

fn status_simple(status: &str) -> String {
    match status.to_lowercase().as_str() {
        "charging" => "Mengisi".into(),
        "discharging" => "Dipakai".into(),
        "not charging" => "Berhenti mengisi".into(),
        "full" => "Penuh".into(),
        _ => status.to_string(),
    }
}

fn behaviour_simple(behaviour: &str) -> String {
    match behaviour {
        "auto" => "Auto".into(),
        "inhibit-charge" => "Stop Charge".into(),
        "force-discharge" => "Force Discharge".into(),
        _ => behaviour.to_string(),
    }
}

fn health_label(percent: f64) -> &'static str {
    if percent >= 90.0 {
        "Sangat baik"
    } else if percent >= 80.0 {
        "Baik"
    } else if percent >= 60.0 {
        "Cukup"
    } else {
        "Lemah"
    }
}

fn send_socket(path: &str, command: &str) -> Result<String, String> {
    let mut stream = UnixStream::connect(path).map_err(|e| {
        format!("tidak dapat terhubung ke layanan ({path}): {e}")
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    stream
        .write_all(command.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("gagal mengirim perintah: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("gagal membaca respons layanan: {e}"))?;
    let line = line.trim();
    if let Some(msg) = line.strip_prefix("OK ") {
        Ok(msg.to_string())
    } else if let Some(msg) = line.strip_prefix("ERR ") {
        Err(msg.to_string())
    } else if line.starts_with('{') {
        // The fan daemon answers `status` with a raw JSON object.
        Ok(line.to_string())
    } else if line.is_empty() {
        Err("layanan tidak memberi respons".into())
    } else {
        Err(line.to_string())
    }
}

fn send_command(command: &str) -> Result<String, String> {
    send_socket(SOCKET_PATH, command)
}

fn fan_command(command: &str) -> Result<String, String> {
    send_socket(FAN_SOCKET_PATH, command)
}

#[derive(Default)]
struct FanStatus {
    mode: String,
    true_temp: Option<f64>,
    tz0: Option<f64>,
    fanr: Option<u32>,
    r71: Option<u32>,
    r80: Option<u32>,
    rdb: Option<u32>,
}

fn json_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("\"{key}\":");
    let start = json.find(&pattern)? + pattern.len();
    let rest = json[start..].trim_start();
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    let value = rest[..end].trim();
    if value == "null" {
        None
    } else {
        Some(value)
    }
}

impl FanStatus {
    fn parse(json: &str) -> Option<Self> {
        let mode = json_field(json, "mode")?
            .trim_matches('"')
            .to_string();
        Some(Self {
            mode,
            true_temp: json_field(json, "true_temp").and_then(|v| v.parse().ok()),
            tz0: json_field(json, "tz0").and_then(|v| v.parse().ok()),
            fanr: json_field(json, "fanr").and_then(|v| v.parse().ok()),
            r71: json_field(json, "r71").and_then(|v| v.parse().ok()),
            r80: json_field(json, "r80").and_then(|v| v.parse().ok()),
            rdb: json_field(json, "rdb").and_then(|v| v.parse().ok()),
        })
    }
}

fn refresh(ui: &Ui, include_logs: bool) {
    let cfg = load_config();
    let base = format!("/sys/class/power_supply/{}", cfg.battery);
    let cap = read_i32(&format!("{base}/capacity"));
    let status = read_trim(&format!("{base}/status")).unwrap_or_else(|| "–".into());
    let charge_now = read_i64(&format!("{base}/charge_now"));
    let charge_full = read_i64(&format!("{base}/charge_full"));
    let charge_design = read_i64(&format!("{base}/charge_full_design"));
    let cycle_count = read_i64(&format!("{base}/cycle_count"));
    let technology = read_trim(&format!("{base}/technology"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "–".into());
    let voltage = read_i64(&format!("{base}/voltage_now"));
    let beh_text = read_trim(&format!("{base}/charge_behaviour")).unwrap_or_default();
    let current_beh = parse_current_behaviour(&beh_text);
    let ac_online = read_i32(&format!(
        "/sys/class/power_supply/{}/online",
        cfg.ac_supply
    ))
    .map(|v| v == 1);
    let full_once = Path::new(MARKER_PATH).exists();
    let daemon_active = daemon_is_active();
    let module_loaded = module_is_loaded();
    let sysfs_available = Path::new(&format!("{base}/charge_behaviour")).exists();

    let cap_val = cap.unwrap_or(0).clamp(0, 100);
    ui.cap_label.set_text(&format!("{cap_val}"));
    ui.progress.set_fraction(cap_val as f64 / 100.0);
    for class in ["high", "low"] {
        ui.progress.remove_css_class(class);
    }
    if cap_val >= 80 {
        ui.progress.add_css_class("high");
    } else if cap_val <= 25 {
        ui.progress.add_css_class("low");
    }

    ui.status_label.set_text(&status_simple(&status));
    for class in ["status-charging", "status-discharging", "status-idle"] {
        ui.status_label.remove_css_class(class);
    }
    let status_class = match status.to_lowercase().as_str() {
        "charging" => "status-charging",
        "discharging" => "status-discharging",
        _ => "status-idle",
    };
    ui.status_label.add_css_class(status_class);

    ui.stat_now.set_text(&format_mah(charge_now));
    ui.stat_full.set_text(&format_mah(charge_full));
    ui.stat_voltage.set_text(
        &voltage
            .map(|v| format!("{:.2} V", v as f64 / 1_000_000.0))
            .unwrap_or_else(|| "–".into()),
    );
    let health_percent = match (charge_full, charge_design) {
        (Some(full), Some(design)) if design > 0 => Some(full as f64 / design as f64 * 100.0),
        _ => None,
    };
    let health = health_percent
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "–".into());
    ui.stat_health.set_text(&health);
    ui.health_value.set_text(&health);
    ui.health_status.set_text(
        &health_percent
            .map(health_label)
            .unwrap_or("Tidak tersedia")
            .to_string(),
    );
    ui.health_design.set_text(&format_mah_plain(charge_design));
    ui.health_full_now.set_text(&format_mah_plain(charge_full));
    ui.health_cycles.set_text(
        &cycle_count
            .map(|c| format!("{c} siklus"))
            .unwrap_or_else(|| "–".into()),
    );
    ui.health_tech.set_text(&technology);
    ui.behaviour_label.set_text(
        &current_beh
            .as_deref()
            .map(behaviour_simple)
            .unwrap_or_else(|| "–".into()),
    );
    ui.update_label.set_text(&format!(
        "Terakhir diperbarui: {}",
        Command::new("date")
            .arg("+%Y-%m-%d %H:%M:%S")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    ));
    ui.full_banner.set_visible(full_once);
    ui.full_btn.set_visible(!full_once);
    ui.cancel_full_btn.set_visible(full_once);

    match ac_online {
        Some(true) => set_badge(&ui.ac_badge, "Adaptor: terpasang", "ok"),
        Some(false) => set_badge(&ui.ac_badge, "Adaptor: tidak terpasang", "warn"),
        None => set_badge(&ui.ac_badge, "Adaptor: tidak diketahui", "bad"),
    }
    if daemon_active {
        set_badge(&ui.daemon_badge, "Layanan: aktif", "ok");
    } else {
        set_badge(&ui.daemon_badge, "Layanan: mati", "bad");
    }
    if module_loaded && sysfs_available {
        set_badge(&ui.module_badge, "Modul: siap", "ok");
    } else {
        set_badge(&ui.module_badge, "Modul: tidak siap", "bad");
    }

    let editing = ui.stop_spin.has_focus()
        || ui.resume_spin.has_focus()
        || ui.poll_spin.has_focus();
    if !editing {
        ui.stop_spin.set_value(cfg.stop as f64);
        ui.resume_spin.set_value(cfg.resume as f64);
        ui.poll_spin.set_value(cfg.poll as f64);
    }

    if include_logs {
        let logs = recent_logs();
        let buffer = ui.logs_view.buffer();
        let at_bottom = ui
            .logs_view
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.downcast::<ScrolledWindow>().ok())
            .map(|sw| {
                let v = sw.vadjustment();
                v.value() + v.page_size() >= v.upper() - 30.0
            })
            .unwrap_or(true);
        buffer.set_text(&logs);
        if at_bottom {
            if let Some(sw) = ui
                .logs_view
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.downcast::<ScrolledWindow>().ok())
            {
                let v = sw.vadjustment();
                v.set_value(v.upper() - v.page_size());
            }
        }
    }
}

fn format_mah(value: Option<i64>) -> String {
    match value {
        Some(v) => format!("{} mAh", (v + 500) / 1000),
        None => "–".into(),
    }
}

fn format_mah_plain(value: Option<i64>) -> String {
    match value {
        Some(v) => format!("{} mAh", (v + 500) / 1000),
        None => "–".into(),
    }
}

fn run_action(ui: &Ui, command: &str) {
    match send_command(command) {
        Ok(msg) => {
            notify(ui, &msg, false);
            refresh(ui, true);
        }
        Err(err) => notify(ui, &format!("Gagal: {err}"), true),
    }
}

fn opt_temp(value: Option<f64>) -> String {
    value
        .map(|t| format!("{t:.1} °C"))
        .unwrap_or_else(|| "–".into())
}

fn refresh_fan(ui: &Ui) {
    let parsed = fan_command("status")
        .ok()
        .and_then(|reply| FanStatus::parse(&reply));
    let buttons = [
        ("auto", &ui.fan_auto_btn),
        ("boost", &ui.fan_boost_btn),
        ("max", &ui.fan_max_btn),
    ];

    match parsed {
        Some(fan) => {
            set_badge(&ui.fan_service_badge, "Layanan fan: aktif", "ok");
            ui.fan_rpm_label.set_text(&match fan.fanr {
                Some(rpm) => format!("{rpm} RPM"),
                None => "– RPM".into(),
            });
            ui.fan_true_label.set_text(&opt_temp(fan.true_temp));
            ui.fan_tz0_label.set_text(&opt_temp(fan.tz0));
            ui.fan_rdb_label.set_text(&match fan.rdb {
                Some(v) => format!("0x{v:02x} ({v} °C)"),
                None => "–".into(),
            });
            ui.fan_level_label.set_text(&match fan.r71 {
                Some(level) => match fan.r80 {
                    Some(status) => format!("0x{level:02x} / 0x{status:02x}"),
                    None => format!("0x{level:02x}"),
                },
                None => "–".into(),
            });
            let label = match fan.mode.as_str() {
                "boost" => "Boost",
                "max" => "Max",
                "auto" => "Auto",
                other => other,
            };
            set_badge(&ui.fan_mode_badge, &format!("Mode: {label}"), "");
            for (mode, btn) in buttons {
                btn.set_sensitive(true);
                if fan.mode == mode {
                    btn.add_css_class("suggested-action");
                } else {
                    btn.remove_css_class("suggested-action");
                }
            }
        }
        None => {
            set_badge(&ui.fan_service_badge, "Layanan fan: mati", "bad");
            set_badge(&ui.fan_mode_badge, "Mode: –", "");
            ui.fan_rpm_label.set_text("– RPM");
            ui.fan_true_label.set_text("–");
            ui.fan_tz0_label.set_text("–");
            ui.fan_rdb_label.set_text("–");
            ui.fan_level_label.set_text("–");
            for (_, btn) in buttons {
                btn.set_sensitive(false);
                btn.remove_css_class("suggested-action");
            }
        }
    }
}

fn run_fan_action(ui: &Ui, command: &str) {
    match fan_command(command) {
        Ok(msg) => {
            notify(ui, &format!("Fan: {msg}"), false);
            refresh(ui, true);
            refresh_fan(ui);
        }
        Err(err) => notify(ui, &format!("Fan: {err}"), true),
    }
}

fn stat_block(label: &str, value: &Label) -> GtkBox {
    let bx = GtkBox::new(Orientation::Vertical, 2);
    let l = Label::new(Some(label));
    l.add_css_class("stat-label");
    l.set_halign(Align::Start);
    value.add_css_class("stat-value");
    value.set_halign(Align::Start);
    bx.append(&l);
    bx.append(value);
    bx
}

fn card() -> GtkBox {
    let bx = GtkBox::new(Orientation::Vertical, 12);
    bx.add_css_class("card");
    bx
}

fn section_title(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.add_css_class("section-title");
    label.set_halign(Align::Start);
    label
}

fn build_ui(app: &Application) {
    let provider = CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Battery Care HP 14s")
        .default_width(1060)
        .default_height(860)
        .build();

    let header = HeaderBar::new();
    let title_label = Label::new(Some("Battery Care HP 14s"));
    title_label.add_css_class("title");
    header.set_title_widget(Some(&title_label));
    window.set_titlebar(Some(&header));

    let root = GtkBox::new(Orientation::Vertical, 0);

    let info_bar = InfoBar::new();
    info_bar.set_revealed(false);
    let info_label = Label::new(Some(""));
    info_label.set_wrap(true);
    info_label.set_xalign(0.0);
    info_bar.add_child(&info_label);
    root.append(&info_bar);

    let scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 14);
    content.set_margin_top(18);
    content.set_margin_bottom(22);
    content.set_margin_start(18);
    content.set_margin_end(18);

    // Top row: battery status card + quick actions card
    let top_row = GtkBox::new(Orientation::Horizontal, 14);
    top_row.set_homogeneous(true);

    let status_card = card();
    status_card.set_hexpand(true);
    status_card.append(&section_title("Status Baterai"));

    let percent_row = GtkBox::new(Orientation::Horizontal, 10);
    let cap_label = Label::new(Some("–"));
    cap_label.add_css_class("battery-percent");
    let percent_sign = Label::new(Some("%"));
    percent_sign.add_css_class("title-1");
    let status_label = Label::new(Some("–"));
    status_label.add_css_class("title-3");
    percent_row.append(&cap_label);
    percent_row.append(&percent_sign);
    percent_row.append(&status_label);
    status_card.append(&percent_row);

    let progress = ProgressBar::new();
    progress.set_hexpand(true);
    status_card.append(&progress);

    let stats_grid = Grid::new();
    stats_grid.set_column_spacing(16);
    stats_grid.set_row_spacing(12);
    stats_grid.set_column_homogeneous(true);
    let stat_now = Label::new(Some("–"));
    let stat_full = Label::new(Some("–"));
    let stat_voltage = Label::new(Some("–"));
    let stat_health = Label::new(Some("–"));
    stats_grid.attach(&stat_block("KAPASITAS TERISI", &stat_now), 0, 0, 1, 1);
    stats_grid.attach(&stat_block("KAPASITAS PENUH", &stat_full), 1, 0, 1, 1);
    stats_grid.attach(&stat_block("TEGANGAN", &stat_voltage), 0, 1, 1, 1);
    stats_grid.attach(&stat_block("KESEHATAN BATERAI", &stat_health), 1, 1, 1, 1);
    status_card.append(&stats_grid);

    let beh_row = GtkBox::new(Orientation::Horizontal, 8);
    let beh_title = Label::new(Some("Mode firmware saat ini:"));
    beh_title.add_css_class("hint");
    let behaviour_label = Label::new(Some("–"));
    behaviour_label.add_css_class("heading");
    beh_row.append(&beh_title);
    beh_row.append(&behaviour_label);
    status_card.append(&beh_row);

    let update_label = Label::new(Some("Terakhir diperbarui: –"));
    update_label.add_css_class("hint");
    update_label.set_halign(Align::Start);
    status_card.append(&update_label);

    let badges_row = GtkBox::new(Orientation::Horizontal, 8);
    let ac_badge = Label::new(Some("Adaptor: …"));
    let daemon_badge = Label::new(Some("Layanan: …"));
    let module_badge = Label::new(Some("Modul: …"));
    for b in [&ac_badge, &daemon_badge, &module_badge] {
        b.add_css_class("badge");
        badges_row.append(b);
    }
    status_card.append(&badges_row);
    top_row.append(&status_card);

    let actions_card = card();
    actions_card.set_hexpand(true);
    actions_card.append(&section_title("Aksi Cepat"));

    let full_banner = Label::new(Some(
        "Mode isi penuh 100% aktif. Setelah penuh, otomatis balik ke batas normal.",
    ));
    full_banner.add_css_class("full-banner");
    full_banner.set_wrap(true);
    full_banner.set_visible(false);
    actions_card.append(&full_banner);

    let btn_actions = GtkBox::new(Orientation::Vertical, 9);
    let row1 = GtkBox::new(Orientation::Horizontal, 8);
    row1.set_homogeneous(true);
    let care_btn = Button::with_label("Battery Care 80/40");
    care_btn.add_css_class("suggested-action");
    care_btn.set_hexpand(true);
    let balanced_btn = Button::with_label("Seimbang 80/75");
    balanced_btn.set_hexpand(true);
    row1.append(&care_btn);
    row1.append(&balanced_btn);
    btn_actions.append(&row1);

    let full_btn = Button::with_label("Isi Penuh 100% (sekali)");
    full_btn.add_css_class("pill");
    full_btn.add_css_class("suggested-action");
    btn_actions.append(&full_btn);

    let cancel_full_btn = Button::with_label("Batalkan Isi Penuh");
    cancel_full_btn.add_css_class("destructive-action");
    cancel_full_btn.set_visible(false);
    btn_actions.append(&cancel_full_btn);
    actions_card.append(&btn_actions);

    let actions_hint = Label::new(Some(
        "80/40 paling aman buat umur baterai. Isi penuh cuma kalau butuh 100% sekali jalan.",
    ));
    actions_hint.add_css_class("hint");
    actions_hint.set_wrap(true);
    actions_hint.set_xalign(0.0);
    actions_card.append(&actions_hint);
    top_row.append(&actions_card);
    content.append(&top_row);

    // Fan control card (hp14s-fan daemon over /run/hp14s-fan/control.sock)
    let fan_card = card();
    let fan_head = GtkBox::new(Orientation::Horizontal, 8);
    fan_head.append(&section_title("Kontrol Fan"));
    let fan_service_badge = Label::new(Some("Layanan fan: …"));
    fan_service_badge.add_css_class("badge");
    fan_service_badge.set_halign(Align::End);
    fan_service_badge.set_hexpand(true);
    fan_head.append(&fan_service_badge);
    fan_card.append(&fan_head);

    let fan_top = GtkBox::new(Orientation::Horizontal, 24);
    let fan_rpm_label = Label::new(Some("– RPM"));
    fan_rpm_label.add_css_class("fan-rpm");
    fan_rpm_label.set_halign(Align::Start);
    fan_top.append(&fan_rpm_label);

    let fan_mode_box = GtkBox::new(Orientation::Vertical, 4);
    let fan_mode_caption = Label::new(Some("MODE AKTIF"));
    fan_mode_caption.add_css_class("stat-label");
    fan_mode_caption.set_halign(Align::Start);
    let fan_mode_badge = Label::new(Some("–"));
    fan_mode_badge.add_css_class("badge");
    fan_mode_badge.set_halign(Align::Start);
    fan_mode_box.append(&fan_mode_caption);
    fan_mode_box.append(&fan_mode_badge);
    fan_top.append(&fan_mode_box);
    fan_card.append(&fan_top);

    let fan_grid = Grid::new();
    fan_grid.set_column_spacing(16);
    fan_grid.set_row_spacing(12);
    fan_grid.set_column_homogeneous(true);
    let fan_true_label = Label::new(Some("–"));
    let fan_tz0_label = Label::new(Some("–"));
    let fan_rdb_label = Label::new(Some("–"));
    let fan_level_label = Label::new(Some("–"));
    fan_grid.attach(&stat_block("SUHU CPU (ASLI)", &fan_true_label), 0, 0, 1, 1);
    fan_grid.attach(&stat_block("SUHU EC / TZ0", &fan_tz0_label), 1, 0, 1, 1);
    fan_grid.attach(&stat_block("EC 0xDB", &fan_rdb_label), 2, 0, 1, 1);
    fan_grid.attach(&stat_block("LEVEL FAN", &fan_level_label), 3, 0, 1, 1);
    fan_card.append(&fan_grid);

    let fan_btn_row = GtkBox::new(Orientation::Horizontal, 8);
    fan_btn_row.set_homogeneous(true);
    let fan_auto_btn = Button::with_label("Auto (kurva EC)");
    let fan_boost_btn = Button::with_label("Boost (~3300 RPM)");
    let fan_max_btn = Button::with_label("Max (~4200 RPM)");
    for btn in [&fan_auto_btn, &fan_boost_btn, &fan_max_btn] {
        btn.set_hexpand(true);
        fan_btn_row.append(btn);
    }
    fan_card.append(&fan_btn_row);

    let fan_hint = Label::new(Some(
        "Auto = fan ikut kurva EC. Boost = fan dinaikkan (~3300 RPM) tanpa mengganggu suhu asli. \
         Max = paksa fan paling kencang (~4200 RPM). Kalau layanan fan mati atau crash, EC otomatis ambil alih.",
    ));
    fan_hint.add_css_class("hint");
    fan_hint.set_wrap(true);
    fan_hint.set_xalign(0.0);
    fan_card.append(&fan_hint);
    content.append(&fan_card);

    // Settings card
    let settings_card = card();
    settings_card.append(&section_title("Pengaturan Batas"));
    let form_row = GtkBox::new(Orientation::Horizontal, 14);
    let stop_spin = SpinButton::with_range(1.0, 100.0, 1.0);
    let resume_spin = SpinButton::with_range(1.0, 99.0, 1.0);
    let poll_spin = SpinButton::with_range(5.0, 3600.0, 5.0);
    for (label_text, spin) in [
        ("Stop charge (%)", &stop_spin),
        ("Resume charge (%)", &resume_spin),
        ("Cek tiap (detik)", &poll_spin),
    ] {
        let field = GtkBox::new(Orientation::Vertical, 5);
        let label = Label::new(Some(label_text));
        label.add_css_class("stat-label");
        label.set_halign(Align::Start);
        spin.set_numeric(true);
        spin.set_width_chars(8);
        field.append(&label);
        field.append(spin);
        form_row.append(&field);
    }
    let save_btn = Button::with_label("Simpan & Terapkan");
    save_btn.add_css_class("suggested-action");
    save_btn.set_valign(Align::End);
    form_row.append(&save_btn);
    settings_card.append(&form_row);

    let cfg_hint = Label::new(Some(
        "Pengisian berhenti di Stop charge, lalu mulai lagi setelah baterai turun sampai Resume charge. Resume harus lebih kecil dari Stop charge.",
    ));
    cfg_hint.add_css_class("hint");
    cfg_hint.set_wrap(true);
    cfg_hint.set_xalign(0.0);
    settings_card.append(&cfg_hint);

    let manual_sep = gtk::Separator::new(Orientation::Horizontal);
    manual_sep.set_margin_top(4);
    settings_card.append(&manual_sep);

    let manual_title = Label::new(Some("KONTROL MANUAL"));
    manual_title.add_css_class("manual-title");
    manual_title.set_halign(Align::Start);
    settings_card.append(&manual_title);

    let manual_row = GtkBox::new(Orientation::Horizontal, 8);
    manual_row.set_homogeneous(true);
    let auto_btn = Button::with_label("Auto (normal)");
    let inhibit_btn = Button::with_label("Stop Charge");
    let force_btn = Button::with_label("Force Discharge");
    force_btn.add_css_class("destructive-action");
    manual_row.append(&auto_btn);
    manual_row.append(&inhibit_btn);
    manual_row.append(&force_btn);
    settings_card.append(&manual_row);

    let manual_hint = Label::new(Some(
        "Stop Charge = baterai berhenti diisi walau adaptor terpasang. Force Discharge = baterai dipaksa turun walau adaptor terpasang (jarang dipakai).",
    ));
    manual_hint.add_css_class("hint");
    manual_hint.set_wrap(true);
    manual_hint.set_xalign(0.0);
    settings_card.append(&manual_hint);
    content.append(&settings_card);

    // Battery health card
    let health_card = card();
    health_card.append(&section_title("Battery Health"));

    let health_top = GtkBox::new(Orientation::Horizontal, 12);
    let health_value = Label::new(Some("–"));
    health_value.add_css_class("health-percent");
    let health_status = Label::new(Some("–"));
    health_status.add_css_class("title-3");
    health_top.append(&health_value);
    health_top.append(&health_status);
    health_card.append(&health_top);

    let health_grid = Grid::new();
    health_grid.set_column_spacing(16);
    health_grid.set_row_spacing(12);
    health_grid.set_column_homogeneous(true);
    let health_design = Label::new(Some("–"));
    let health_full_now = Label::new(Some("–"));
    let health_cycles = Label::new(Some("–"));
    let health_tech = Label::new(Some("–"));
    health_grid.attach(&stat_block("KAPASITAS DESAIN", &health_design), 0, 0, 1, 1);
    health_grid.attach(&stat_block("KAPASITAS PENUH SEKARANG", &health_full_now), 1, 0, 1, 1);
    health_grid.attach(&stat_block("SIKLUS PENGISIAN", &health_cycles), 0, 1, 1, 1);
    health_grid.attach(&stat_block("TEKNOLOGI", &health_tech), 1, 1, 1, 1);
    health_card.append(&health_grid);

    let health_hint = Label::new(Some(
        "Battery health = kapasitas penuh sekarang ÷ kapasitas desain. Baterai baru biasanya 100%, angkanya bisa turun seiring pemakaian.",
    ));
    health_hint.add_css_class("hint");
    health_hint.set_wrap(true);
    health_hint.set_xalign(0.0);
    health_card.append(&health_hint);
    content.append(&health_card);

    // Logs card
    let logs_card = card();
    logs_card.append(&section_title("Log Aktivitas"));
    let logs_view = TextView::new();
    logs_view.set_editable(false);
    logs_view.set_cursor_visible(false);
    logs_view.set_monospace(true);
    logs_view.set_wrap_mode(WrapMode::WordChar);
    logs_view.add_css_class("log-view");
    let logs_scroll = ScrolledWindow::builder()
        .min_content_height(170)
        .hexpand(true)
        .build();
    logs_scroll.add_css_class("log-scroll");
    logs_scroll.set_child(Some(&logs_view));
    logs_card.append(&logs_scroll);
    content.append(&logs_card);

    scroll.set_child(Some(&content));
    root.append(&scroll);
    window.set_child(Some(&root));

    let ui = Ui {
        window: window.clone(),
        cap_label,
        status_label,
        progress,
        stat_now,
        stat_full,
        stat_voltage,
        stat_health,
        health_value,
        health_status,
        health_design,
        health_full_now,
        health_cycles,
        health_tech,
        behaviour_label,
        ac_badge,
        daemon_badge,
        module_badge,
        fan_service_badge,
        fan_mode_badge,
        fan_rpm_label,
        fan_true_label,
        fan_tz0_label,
        fan_rdb_label,
        fan_level_label,
        fan_auto_btn: fan_auto_btn.clone(),
        fan_boost_btn: fan_boost_btn.clone(),
        fan_max_btn: fan_max_btn.clone(),
        update_label,
        full_banner,
        full_btn: full_btn.clone(),
        cancel_full_btn: cancel_full_btn.clone(),
        stop_spin,
        resume_spin,
        poll_spin,
        logs_view,
        info_bar,
        info_label,
    };

    {
        let ui = ui.clone();
        care_btn.connect_clicked(move |_| run_action(&ui, "PRESET care"));
    }
    {
        let ui = ui.clone();
        balanced_btn.connect_clicked(move |_| run_action(&ui, "PRESET balanced"));
    }
    {
        let ui = ui.clone();
        full_btn.connect_clicked(move |_| run_action(&ui, "PRESET full_once"));
    }
    {
        let ui = ui.clone();
        cancel_full_btn.connect_clicked(move |_| run_action(&ui, "PRESET cancel_full"));
    }
    {
        let ui = ui.clone();
        save_btn.connect_clicked(move |_| {
            let stop = ui.stop_spin.value().round() as i32;
            let resume = ui.resume_spin.value().round() as i32;
            let poll = ui.poll_spin.value().round() as i32;
            if resume >= stop {
                notify(&ui, "Resume charge harus lebih kecil dari Stop charge", true);
                return;
            }
            run_action(&ui, &format!("SET_CONFIG {stop} {resume} {poll}"));
        });
    }
    {
        let ui = ui.clone();
        auto_btn.connect_clicked(move |_| run_action(&ui, "SET_BEHAVIOUR auto"));
    }
    {
        let ui = ui.clone();
        inhibit_btn.connect_clicked(move |_| run_action(&ui, "SET_BEHAVIOUR inhibit-charge"));
    }
    {
        let ui = ui.clone();
        force_btn.connect_clicked(move |_| {
            let dialog = MessageDialog::builder()
                .transient_for(&ui.window)
                .modal(true)
                .message_type(MessageType::Warning)
                .buttons(gtk::ButtonsType::YesNo)
                .text("Aktifkan Force Discharge?")
                .secondary_text(
                    "Baterai akan dipaksa turun walaupun adaptor terpasang. Biasanya tidak perlu dipakai.",
                )
                .build();
            let ui = ui.clone();
            dialog.connect_response(move |dialog, response| {
                if response == ResponseType::Yes {
                    run_action(&ui, "SET_BEHAVIOUR force-discharge");
                }
                dialog.close();
            });
            dialog.present();
        });
    }

    for (btn, mode) in [
        (&fan_auto_btn, "auto"),
        (&fan_boost_btn, "boost"),
        (&fan_max_btn, "max"),
    ] {
        let ui = ui.clone();
        btn.connect_clicked(move |_| run_fan_action(&ui, mode));
    }

    refresh(&ui, true);
    refresh_fan(&ui);

    let tick = Rc::new(RefCell::new(0u32));
    let ui_refresh = ui.clone();
    gtk::glib::timeout_add_seconds_local(2, move || {
        let mut t = tick.borrow_mut();
        *t += 1;
        let include_logs = *t % 3 == 0;
        drop(t);
        refresh(&ui_refresh, include_logs);
        refresh_fan(&ui_refresh);
        gtk::glib::ControlFlow::Continue
    });

    window.present();
}

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
