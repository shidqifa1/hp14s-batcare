# hp14s-batcare

Battery charge limit (stop 80%, resume 40%) untuk HP Laptop 14s-dk1xxx
(14s-dk1122au), board `879E`.

Project ini mem-patch `hp-wmi` agar HP WMI command `0x2B` (`GBCO`/`SBCO`)
mengekspos standar `/sys/class/power_supply/BAT0/charge_behaviour`, lalu
mengatur pengisian otomatis lewat daemon + aplikasi desktop Rust/GTK4.

## Referensi pengujian

Diuji di HP Laptop 14s-dk1122au, BIOS F.75, EC 84.54, Ubuntu 26.04,
kernel `7.0.0-48-generic`, Secure Boot enabled.

- Analisis ACPI/WMI lengkap: `analysis/FINDINGS.md`.
- Modul `hp-wmi` patched: source exact Ubuntu `7.0.0-48` + backport charge
  control dari mainline + quirk board `879E`.
- Cutoff 80% terbukti di firmware/EC: `inhibit-charge` membuat status
  `Not charging` dan `charge_now` tidak naik.
- Fix bug 81% setelah cabut/colok adaptor: daemon reassert mode saat AC
  online dan periodik tiap 5 menit.
- **Catatan:** repo ini tidak menyertakan MOK private key maupun modul signed
  (`mok/` dan `dist/` di-ignore). Generate dan sign modul sendiri di mesin
  masing-masing.

## Instalasi

Prasyarat: Ubuntu/Debian dengan kernel headers untuk kernel yang dipakai
(`linux-headers-$(uname -r)`), `openssl`, `mokutil`, Rust + Cargo, dan
header GTK4 (`libgtk-4-dev`).

1. Generate MOK keypair (sekali saja) lalu import ke MokManager:
   ```bash
   scripts/gen_mok.sh
   sudo scripts/import_mok.sh
   ```
   Reboot, lalu di layar biru **Perform MOK management** pilih
   `Enroll MOK` → `Continue` → key `CN=hp14s-batcare MOK` → masukkan
   password MOK (default `hp14s-mok`, bisa di-override lewat env
   `MOK_PASSWORD`) → `Reboot`.
2. Pastikan Secure Boot masih enabled dan MOK terdaftar:
   ```bash
   mokutil --test-key mok/MOK.der
   mokutil --list-enrolled
   ```
3. Build + sign modul `hp-wmi`:
   ```bash
   cd kernel/hp-wmi
   make -C /lib/modules/$(uname -r)/build M=$PWD modules
   cd ../..
   scripts/sign_module.sh
   ```
   Source sudah disesuaikan untuk kernel `7.0.0-48-generic`; untuk versi
   kernel lain sesuaikan source-nya lalu build ulang.
4. Pasang modul (root/pkexec):
   ```bash
   sudo scripts/install_module.sh
   ```
   Cek:
   ```bash
   cat /sys/class/power_supply/BAT0/charge_behaviour
   # contoh output: auto [inhibit-charge] force-discharge
   ```
5. Uji manual saat adaptor terpasang (root):
   ```bash
   echo inhibit-charge > /sys/class/power_supply/BAT0/charge_behaviour
   cat /sys/class/power_supply/BAT0/status
   echo auto > /sys/class/power_supply/BAT0/charge_behaviour
   ```
6. Pasang daemon + CLI:
   ```bash
   sudo scripts/install_daemon.sh
   hp14s-batcare status
   ```
7. Build + pasang aplikasi desktop Rust (GTK4):
   ```bash
   cd app && cargo build --release && cd ..
   sudo scripts/install_ui.sh
   ```
   Setelah terpasang, cari **Battery Care HP 14s** di app grid GNOME lalu
   klik kanan → **Pin to Dash** supaya muncul di dock. Bisa juga dijalankan
   dari terminal dengan `hp14s-batcare-ui`.

## Aplikasi desktop (Rust + GTK4)

Native app di `app/` (crate Rust, dua binary):

- `hp14s-batcare-ui` — GUI GTK4 sebagai user biasa; membaca status langsung
  dari sysfs/config dan menampilkan update tiap 2 detik.
- `hp14s-batcare-agent` — helper service root
  (`systemd/hp14s-batcare-agent.service`) yang listen di Unix socket
  `/run/hp14s-batcare/control.sock` (bukan web/HTTP, hanya lokal, socket
  group = user desktop) untuk operasi root: tulis config, tulis
  `charge_behaviour`, marker full-charge, dan restart daemon.

Fitur aplikasi:

- Status baterai live: persentase, status, kapasitas mAh, tegangan,
  mode firmware (`charge_behaviour`), status adaptor, layanan/modul, dan log.
- Kartu **Battery Health**: persen kesehatan, kondisi baterai (Sangat baik /
  Baik / Cukup / Lemah), kapasitas desain vs kapasitas penuh sekarang,
  jumlah siklus pengisian, dan teknologi baterai.
- Preset **Battery Care 80/40** (stop 80%, resume 40%, poll 30s) dan
  **Seimbang 80/75**.
- **Isi Penuh 100% (sekali)**: menulis marker
  `/run/hp14s-batcare/full-charge-once` dan mode `auto`; daemon mengisi
  sampai 100%, lalu menulis `inhibit-charge`, menghapus marker, dan kembali
  ke limit stop/resume normal. Tombol **Batalkan Mode Isi Penuh** tersedia
  selama mode ini aktif.
- Edit stop/resume/poll langsung dari app (validasi `resume < stop`,
  `1 <= resume < stop <= 100`, poll `5..3600` detik); menyimpan akan
  restart daemon otomatis.
- Kontrol manual mode firmware: `auto`, `inhibit-charge`, `force-discharge`
  (force-discharge perlu konfirmasi).

Uninstall app: `sudo scripts/uninstall_ui.sh`.

## File penting

| Path | Fungsi |
|------|--------|
| `analysis/FINDINGS.md` | Laporan reverse engineering DSDT/WMI |
| `kernel/hp-wmi/hp-wmi.c` | Source patched 7.0.0-48 |
| `kernel/acpi-call/` | Source `acpi_call` (opsional untuk diagnosis) |
| `mok/` | Dibuat lokal oleh `scripts/gen_mok.sh` (di-ignore) |
| `dist/` | Modul signed hasil `scripts/sign_module.sh` (di-ignore) |
| `daemon/hp14s-batcare-daemon.py` | Daemon hysteresis 80/40 + reassert AC + mode 100% sekali |
| `daemon/hp14s-batcare` | CLI status/set |
| `app/` | Aplikasi desktop Rust + GTK4 (`hp14s-batcare-ui`, `hp14s-batcare-agent`) |
| `assets/hp14s-batcare.svg` | Ikon aplikasi untuk dock/app grid |
| `packaging/id.shidqifa.Hp14sBatteryCare.desktop` | Launcher desktop GNOME |
| `systemd/hp14s-batcare.service` | Unit systemd daemon |
| `systemd/hp14s-batcare-agent.service` | Unit systemd helper Unix-socket app |
| `config/hp14s-batcare.conf` | Config default |
| `scripts/gen_mok.sh` | Generate keypair MOK baru |
| `scripts/sign_module.sh` | Sign ulang modul |
| `scripts/import_mok.sh` | Queue MOK ke MokNew |
| `scripts/install_module.sh` | Pasang + load hp-wmi patched |
| `scripts/uninstall_module.sh` | Kembali ke hp-wmi bawaan |
| `scripts/install_daemon.sh` | Pasang/update daemon + systemd |
| `scripts/uninstall_daemon.sh` | Hapus daemon + systemd |
| `scripts/install_ui.sh` | Pasang/update aplikasi desktop + helper + launcher |
| `scripts/uninstall_ui.sh` | Hapus aplikasi desktop + helper |

## Hasil uji

- 2026-12-16: charger dicolok di 73%, naik ke 80%, daemon otomatis menulis
  `inhibit-charge`, status menjadi `Not charging`, `charge_now` tetap
  (tidak naik ke 81%). Log: `analysis/charge_test_80.log`.
- 2026-12-16: diuji bertahan di 80% dengan adaptor terpasang >1 jam;
  `charge_now` konstan, reassert periodik berjalan.
- MOK enrolled, Secure Boot tetap enabled, modul signed loaded.

## Catatan

- `mok/` (private key) dan `dist/` (modul signed) tidak di-commit; jangan
  upload private key MOK ke mana pun.
- Daemon menulis `inhibit-charge` saat kapasitas >= 80% dan `auto` saat
  kapasitas <= 40%.
- Fix bug naik ke 81% setelah cabut/colok ulang charger: EC bisa melepas
  inhibit saat adaptor dicabut sementara cache sysfs `hp-wmi` masih membaca
  `inhibit-charge`. Sekarang daemon selalu menulis ulang mode yang diinginkan
  setiap kali AC transisi offline -> online (`(AC online: reassert)`), plus
  reassert periodik tiap 300 detik selama AC tersambung dan kapasitas >= stop.
- Mode isi penuh 100% sekali memakai marker
  `/run/hp14s-batcare/full-charge-once`; setelah 100% daemon menulis
  `inhibit-charge`, menghapus marker, dan kembali ke limit normal.
- Jika `GBCO` melaporkan `force-discharge` saat AC tersambung (status firmware
  saat di baterai), daemon mengembalikannya ke `auto` agar tidak memaksa
  discharge saat dicharge.
- Saat daemon berhenti, mode charge tidak diubah (tetap pada kondisi terakhir).
- Modul ini terikat ke kernel `7.0.0-48-generic`; setelah update kernel perlu
  rebuild (`make -C /lib/modules/$(uname -r)/build M=$PWD modules` di
  `kernel/hp-wmi/`) lalu sign ulang dan `install_module.sh`.

## Terkait

- [hp14s-fancontrol](https://github.com/shidqifa1/hp14s-fancontrol) — kontrol
  fan untuk laptop yang sama (tulis EC `0xDB`/DTMP, plafon 4200 RPM, daemon
  + CLI dengan batas aman). Panel **Kontrol Fan** di aplikasi desktop ini
  memakai socket daemon fan tersebut.
