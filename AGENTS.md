# AGENTS.md — Handover for Codex / future maintainers

This file is the working handover for `hp14s-batcare`. Read it before changing
anything. It describes the project, the local machine installation, runtime
behavior, constraints, and known open items.

## 1. Project snapshot

- **Repo (local):** `/home/shidqifa/Documents/hp14s-batcare`
- **GitHub:** <https://github.com/shidqifa1/hp14s-batcare> (public, default branch `main`)
- **Git remote:** `origin` → `https://github.com/shidqifa1/hp14s-batcare.git`
- **User/machine:** `shidqifa@Faadhzzz` (hostname appears sanitized as `hp14s` in
  committed test logs; do not add real hostname or personal data to commits).
- **Hardware target:** HP Laptop 14s-dk1xxx (`14s-dk1122au`), board `879E`,
  BIOS `F.75`, EC `84.54`, CPU AMD Athlon Gold 3150U, kernel
  `7.0.0-48-generic`, Ubuntu 26.04.1 LTS.
- **Purpose:** Native Linux battery charge limiter for this laptop. Stop
  charging at 80%, resume at 40% (configurable hysteresis), while keeping
  Secure Boot enabled. Includes a native Rust/GTK4 desktop app (`Battery Care
  HP 14s`), not a web UI.
- **License / ownership:** personal project by `shidqifa1` (git commits use
  `Shidqi Faadhil Aflah <shidqifa1@users.noreply.github.com>`).

## 2. Architecture

There are three layers:

1. **Patched kernel module `hp-wmi`** (`kernel/hp-wmi/hp-wmi.c`)
   - Backports mainline charge-control support (`HPWMI_BATTERY_CHARGE_MODE
     = 0x2b`) to Ubuntu kernel `7.0.0-48-generic` source and adds board
     quirk `879E`.
   - Exposes `/sys/class/power_supply/BAT0/charge_behaviour` with values
     `auto`, `inhibit-charge`, `force-discharge`.
   - Reads/writes battery mode through ACPI `GBCO`/`SBCO` (`WMAA`/`HWMC`,
     HP WMI command `0x2B`). Full reverse-engineering details are in
     `analysis/FINDINGS.md`.
   - **Module is built against this exact kernel** (`vermagic
     7.0.0-48-generic`). Kernel updates require rebuilding, re-signing, and
     reinstalling.

2. **Root daemon + CLI (`daemon/`)**
   - `daemon/hp14s-batcare-daemon.py` (installed `/usr/local/libexec/hp14s-batcare-daemon.py`)
     runs as systemd service `hp14s-batcare.service`.
   - Hysteresis logic:
     - `capacity >= STOP_PERCENT` → write `inhibit-charge`
     - `capacity <= RESUME_PERCENT` → write `auto`
     - between thresholds → leave current mode unchanged
     - if firmware reports `force-discharge` while AC is online → switch back
       to `auto` (so it does not force-discharge while charger is plugged)
     - on AC offline→online transition, reassert desired mode in case EC
       dropped it
     - while AC is online and capacity >= stop, reassert `inhibit-charge`
       every 300 s
   - One-shot full charge: if `/run/hp14s-batcare/full-charge-once` exists,
     daemon uses `auto` until 100%, then writes `inhibit-charge`, removes
     marker, and returns to normal limit.
   - Config: `/etc/hp14s-batcare.conf` with `BATTERY=BAT0`, `AC_SUPPLY=AC`,
     `STOP_PERCENT=80`, `RESUME_PERCENT=40`, `POLL_SECONDS=30`.
   - `daemon/hp14s-batcare` (installed `/usr/local/bin/hp14s-batcare`) is a
     simple CLI: `status` or `set auto|inhibit-charge|force-discharge`
     (set needs root).

3. **Native desktop app + privileged helper (`app/`, Rust + GTK4)**
   - Crate `app/` produces two binaries:
     - `hp14s-batcare-ui` (installed `/usr/local/bin/hp14s-batcare-ui`):
       ordinary-user GTK4 GUI. Reads sysfs directly and talks to root helper
       over Unix socket. Refreshes status every 2 s.
     - `hp14s-batcare-agent` (installed `/usr/local/libexec/hp14s-batcare-agent`):
       root systemd service `hp14s-batcare-agent.service`, listens on
       `/run/hp14s-batcare/control.sock` (mode `0660`, group `shidqifa` on
       this machine). No HTTP/web listener; legacy web UI was removed.
   - App features:
     - live battery status, capacity, status, charge now/full, voltage,
       charge behaviour, AC badge, daemon/module badges, activity logs;
     - **Battery Health** card (health %, condition labels, design/full
       capacity, cycle count, technology);
     - quick presets **Battery Care 80/40** (`PRESET care`) and **Seimbang
       80/75** (`PRESET balanced`);
     - **Isi Penuh 100% (sekali)** (`PRESET full_once`) and cancel
       (`PRESET cancel_full`);
     - settings form: Stop charge %, Resume charge %, Cek tiap (detik),
       validation `resume < stop`;
     - manual mode buttons: `Auto (normal)`, `Stop Charge`, `Force
       Discharge` (confirmation dialog for force discharge);
     - **Kontrol Fan** panel: talks to the sibling fan daemon socket
       `/run/hp14s-fan/control.sock` (see section 8).
   - UI language is intentionally simple mixed Indonesian/English. Keep it
     that way. In particular, the user disliked the literal phrase “Paksa
     Pengosongan”; use `Stop Charge`, `Force Discharge`, `Auto`, `Battery
     Health`, `Stop charge (%)`, `Resume charge (%)`, `Cek tiap (detik)`.
   - Launcher: `packaging/id.shidqifa.Hp14sBatteryCare.desktop` (installed
     `/usr/share/applications/id.shidqifa.Hp14sBatteryCare.desktop`), app name
     `Battery Care HP 14s`, icon installed at
     `/usr/share/icons/hicolor/scalable/apps/hp14s-batcare.svg`.
     Launch with `gtk-launch id.shidqifa.Hp14sBatteryCare` or
     `hp14s-batcare-ui`.

## 3. Directory map (project root)

| Path | Role |
|------|------|
| `README.md` | User-facing docs (install flow, features, test results) |
| `AGENTS.md` | This handover / agent instructions |
| `analysis/FINDINGS.md` | Reverse-engineering report for ACPI/WMI `GBCO`/`SBCO` |
| `analysis/charge_test_80.log` | Sanitized 80% cutoff test log |
| `config/hp14s-batcare.conf` | Default daemon config |
| `daemon/hp14s-batcare-daemon.py` | Root daemon: hysteresis + reassert + full-once |
| `daemon/hp14s-batcare` | CLI status/set |
| `kernel/hp-wmi/hp-wmi.c` | Patched hp-wmi source for kernel 7.0.0-48 |
| `kernel/hp-wmi/Makefile` | Kernel module build (`obj-m += hp-wmi.o`) |
| `kernel/acpi-call/` | Optional `acpi_call` source used during diagnosis |
| `tools/hpbat.c` | Diagnostic helper source (compiled binary ignored) |
| `app/` | Rust/GTK4 crate (`hp14s-batcare-ui`, `hp14s-batcare-agent`) |
| `app/src/bin/hp14s-batcare-ui.rs` | Native GUI |
| `app/src/bin/hp14s-batcare-agent.rs` | Root Unix-socket helper |
| `assets/hp14s-batcare.svg` | App icon source |
| `packaging/id.shidqifa.Hp14sBatteryCare.desktop` | Desktop launcher |
| `systemd/hp14s-batcare.service` | Daemon unit |
| `systemd/hp14s-batcare-agent.service` | Helper unit (`HP14S_SOCKET_GROUP=__USER__` substituted at install) |
| `scripts/gen_mok.sh` | Generate fresh MOK keypair into `mok/` |
| `scripts/import_mok.sh` | Queue MOK enrollment (default one-time password `hp14s-mok`, override via `MOK_PASSWORD`) |
| `scripts/sign_module.sh` | Sign `hp-wmi.ko` with project MOK |
| `scripts/install_module.sh` | Install signed module to updates dir and load |
| `scripts/uninstall_module.sh` | Restore stock hp-wmi |
| `scripts/install_daemon.sh` | Install/update daemon + CLI + unit |
| `scripts/uninstall_daemon.sh` | Remove daemon/CLI/unit (config kept) |
| `scripts/install_ui.sh` | Install/update UI + helper + launcher/icon; removes legacy web files |
| `scripts/uninstall_ui.sh` | Remove UI/helper/launcher/icon |
| `scripts/dump_acpi.sh`, `collect_fwattr.sh`, `probe_state.sh` | Local diagnostic dumps (generated outputs ignored) |
| `mok/` | **Local only, git-ignored.** Contains `MOK.key` (private), `MOK.crt`, `MOK.der` |
| `dist/` | **Local only, git-ignored.** Signed `.ko` outputs |
| `app/target/`, `tables/`, `analysis/dsl/`, `analysis/ssdt/`, `analysis/fwattr_dump.txt`, `analysis/state_probe.txt`, `tools/hpbat`, `*.ko/*.o/...` | Build/dump artifacts, git-ignored |

## 4. Installed system state on this machine (verified 2026-12-21)

- **Secure Boot:** enabled. Enrolled MOK with Subject/Issuer
  `CN=hp14s-batcare MOK` (`mokutil --list-enrolled`).
- **Installed module:** `/lib/modules/7.0.0-48-generic/updates/hp-wmi.ko`
  (root:root, signed by `hp14s-batcare MOK`, loaded as `hp_wmi`).
- **Services:** `hp14s-batcare.service`, `hp14s-batcare-agent.service`,
  `hp14s-fan.service`, and `tlp.service` are active and enabled.
- **Runtime directory:** `/run/hp14s-batcare/` contains `control.sock`
  (root:shidqifa, `0660`) and optionally `full-charge-once` marker.
- **Configuration:** `/etc/hp14s-batcare.conf` still `STOP_PERCENT=80`,
  `RESUME_PERCENT=40`, `POLL_SECONDS=30`.
- **Recently observed battery state:** 72%, `Discharging`, AC offline,
  `charge_now=2305000` µAh, `charge_full` and `charge_full_design=3200000`
  µAh (Battery Health 100%, condition Sangat baik, cycles 0, Li-ion). Firmware
  currently reports `force-discharge` while on battery (seen in journal as
  known firmware behavior; daemon leaves it while AC is offline and resets it
  when AC is online).
- **UI process:** not running at handover time. Installed UI binary includes
  the Kontrol Fan panel. Source/binary/install timestamps are from Dec 16
  17:41–17:43; repo README was updated Dec 17 to link fancontrol.
- **Known drift to be aware of:** `/etc/systemd/system/hp14s-batcare.service`
  is the Dec 16 installed copy with old `Documentation=file:///home/...`,
  while repo `systemd/hp14s-batcare.service` has `Documentation=https://github.com/shidqifa1/hp14s-batcare`.
  Running `scripts/install_daemon.sh` with root would sync it. Similarly,
  `/etc/systemd/system/hp14s-batcare-agent.service` matches the rendered repo
  unit. Do not assume installed units are always identical to repo sources
  without checking.

## 5. Root-helper Unix socket protocol

Socket: `/run/hp14s-batcare/control.sock`, newline-terminated text commands,
one command per connection. Reply is `OK <msg>\n` or `ERR <msg>\n`
(`PING` returns `OK pong`).

- `PING`
- `SET_CONFIG <stop> <resume> <poll>`
  - validations: stop `1..100`, resume `1..99`, poll `5..3600`,
    `resume < stop`; writes config, removes full-once marker, restarts
    `hp14s-batcare.service`.
- `SET_BEHAVIOUR <auto|inhibit-charge|force-discharge>`
  - validates value, writes `/sys/class/power_supply/BAT0/charge_behaviour`,
    reads it back, removes full-once marker.
- `PRESET care` → config `80/40/30`, restart daemon
- `PRESET balanced` → config `80/75/30`, restart daemon
- `PRESET full_once` → create `/run/hp14s-batcare/full-charge-once`, write
  `auto` (rolls back marker if write fails)
- `PRESET cancel_full` → remove marker, restart daemon

Manual test example:
```bash
python3 - <<'PY'
import socket
s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM); s.settimeout(10)
s.connect('/run/hp14s-batcare/control.sock')
s.sendall(b'PING\n')
print(s.recv(4096).decode().strip())
PY
```

Fan socket `/run/hp14s-fan/control.sock` is separate (owned by the sibling
project, group `shidqifa`). The UI sends `status` and mode commands there and
expects a JSON object for `status` (fields include `mode`, `true_temp`, `tz0`,
`fanr`, `r71`, `r80`, `rdb`).

## 6. Build / install / verify workflow

Run build as ordinary user, root installs via `pkexec` (GUI authentication):

```bash
cd /home/shidqifa/Documents/hp14s-batcare/app
cargo build --release
# then from repo root:
pkexec /home/shidqifa/Documents/hp14s-batcare/scripts/install_ui.sh
```

- `install_ui.sh` uses `PKEXEC_UID` (or `SUDO_UID`, or project owner) to set
  the helper socket group, writes `/etc/systemd/system/hp14s-batcare-agent.service`
  with `__USER__` replaced, enables/restarts the helper, and also removes
  legacy `hp14s-batcare-web.service` files if present.
- Before relaunching/reinstalling UI, stop the running app cleanly:
  `pkill -f '^/usr/local/bin/hp14s-batcare-ui'` (use exact pattern; avoid
  broad `pkill -f hp14s-batcare` which may kill helper/daemon/scripts).
- Launch: `gtk-launch id.shidqifa.Hp14sBatteryCare` or `hp14s-batcare-ui`.

Daemon install:
```bash
sudo /home/shidqifa/Documents/hp14s-batcare/scripts/install_daemon.sh
```
Module rebuild/sign/install (kernel-update path):
```bash
cd /home/shidqifa/Documents/hp14s-batcare/kernel/hp-wmi
make -C /lib/modules/$(uname -r)/build M=$PWD modules
cd ../..
scripts/sign_module.sh
sudo scripts/install_module.sh
```

Useful checks:
```bash
systemctl is-active hp14s-batcare.service hp14s-batcare-agent.service
journalctl -u hp14s-batcare.service -n 20 --no-pager -o cat
for f in capacity status charge_behaviour charge_now charge_full \
         charge_full_design voltage_now cycle_count technology; do
  printf '%-20s %s\n' "$f" "$(cat /sys/class/power_supply/BAT0/$f)"
done
cat /sys/class/power_supply/AC/online
mokutil --sb-state
modinfo -F signer /lib/modules/$(uname -r)/updates/hp-wmi.ko
```

## 7. Behavior notes and pitfalls

- `current_now` is **not available** (`No such device`); use `charge_now` to
  verify charging is stopped (must stay constant) plus `status=Not charging`.
- Battery capacity is reported in µAh (`charge_now`, `charge_full`,
  `charge_full_design`); `capacity` is integer percent.
- `charge_behaviour` sysfs read format looks like
  `auto [inhibit-charge] force-discharge`; brackets mark active mode.
- `GBCO` may report `force-discharge` while running on battery; this is
  normal firmware state, not a bug. Daemon deliberately leaves it while
  `ac_online` is False/unknown, and resets it to `auto` once AC is online and
  capacity is between thresholds.
- On AC offline→online, EC can drop inhibit while cached sysfs still reads
  `inhibit-charge`; daemon handles this with edge reassert plus periodic
  reassert every 300 s.
- When daemon stops, it leaves current firmware charge mode unchanged.
- Secure Boot must stay enabled. Do not disable it or replace the module with
  unsigned binaries. Never commit `mok/` (private key) or `dist/` (signed
  modules); `.gitignore` already covers MOK, dist, kernel/Rust build output,
  local dumps, and compiled helpers. Verify staged files before committing.
- Module is tightly coupled to kernel `7.0.0-48-generic`; after kernel update
  the patched module must be rebuilt against the new headers and re-signed
  with the enrolled MOK (or a new MOK enrolled via reboot MokManager).
- Root actions require GUI `pkexec` approval on this desktop. Do not use
  destructive commands against `/etc`/`/usr/local` without user confirmation.
- Legacy web UI (`hp14s-batcare-web.service`, Python backend + HTML, port
  8765) was fully removed. Keep the app native; do not reintroduce a web UI
  unless explicitly requested.
- User-facing language: keep messages simple mixed Indonesian/English. Avoid
  stiff literal translations. Avoid “Paksa Pengosongan”; use `Stop Charge` /
  `Force Discharge` / `Auto`.

## 8. Related sibling project: `hp14s-fancontrol`

- Local path: `/home/shidqifa/Documents/hp14s-fancontrol`
- GitHub: <https://github.com/shidqifa1/hp14s-fancontrol>
- Controls fan via EC RAM `0xDB`/`DTMP` using signed `hp14s_diag.ko`
  (bound to kernel `7.0.0-48-generic`, autoloaded via
  `/etc/modules-load.d/hp14s-diag.conf`).
- Services/files on this machine: `hp14s-fan.service` active; daemon
  `/usr/local/libexec/hp14s-fan-daemon.py`; CLI `/usr/local/bin/hp14s-fan`;
  config `/etc/hp14s-fan.conf`; socket
  `/run/hp14s-fan/control.sock`.
- Fan modes: `auto` (EC curve), `boost` (~3300 RPM closed loop), `max`
  (~4200 RPM ceiling). Read its README before modifying; safety logic reads
  true CPU temp from `k10temp`/`amdgpu`, never from faked ACPI `tz0`.
- This project’s desktop UI has a **Kontrol Fan** panel that consumes the fan
  daemon socket. Do not break that interface when refactoring the UI.

## 9. Open / pending items (not yet done unless user approves)

1. **TLP CPU performance limit** (was investigated 2026-12-17, not changed):
   - `/etc/tlp.d/99-hp14s.conf` has both
     `CPU_SCALING_MAX_FREQ_ON_AC=1700000` and
     `CPU_SCALING_MAX_FREQ_ON_BAT=1700000`, capping CPU at 1.7 GHz while max
     is 2.4 GHz (`acpi-cpufreq`, governor AC `schedutil`/BAT `ondemand`,
     `CPU_BOOST_ON_AC=1`, `CPU_BOOST_ON_BAT=0`).
   - Proposed fix only if user asks: set `CPU_SCALING_MAX_FREQ_ON_AC=2400000`,
     keep `CPU_SCALING_MAX_FREQ_ON_BAT=1700000` (or another safe value), then
     `pkexec tlp start`. Do not apply without confirmation.
2. **Installed service drift:** sync `/etc/systemd/system/hp14s-batcare.service`
   with repo version via `pkexec scripts/install_daemon.sh` if desired.
3. Optional polish: battery health thresholds currently `>=90 Sangat baik`,
   `>=80 Baik`, `>=60 Cukup`, else `Lemah`; `charge_full` value can vary over
   time with calibration (observed 3.185 Ah → 3.2 Ah), health percentage is
   `charge_full / charge_full_design`.
4. Desktop UI may need re-pin in GNOME dock after reinstall; launcher name is
   `Battery Care HP 14s`.

## 10. Handover first steps for Codex

1. `cd /home/shidqifa/Documents/hp14s-batcare`
2. Check `git status --short` and `git log --oneline -5`; keep working tree
   clean or explain any modifications.
3. Read `README.md`, `analysis/FINDINGS.md`, `app/src/bin/hp14s-batcare-ui.rs`,
   `app/src/bin/hp14s-batcare-agent.rs`, and
   `daemon/hp14s-batcare-daemon.py` as needed.
4. Inspect live state read-only first:
   `systemctl is-active hp14s-batcare.service hp14s-batcare-agent.service`,
   battery sysfs values, `journalctl -u hp14s-batcare.service -n 20 -o cat`.
5. Ask before any root change (`pkexec`) or any battery/EC/kernel/TLP change.
6. Never commit secrets/private keys/dumps; before push run
   `git diff --cached --name-only` and confirm ignored paths stayed ignored.
