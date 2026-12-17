# Analisis DSDT/SSDT — hp14s-batcare

Tanggal: 2026-12-16
Target: HP Laptop 14s-dk1xxx (14s-dk1122au), BIOS F.75, EC 84.54
DMI: board_vendor=`HP`, board_name=`879E`, product_name=`HP Laptop 14s-dk1xxx`

## Ringkasan

Method tersembunyi untuk kontrol pengisian baterai **ADA** di DSDT dan bisa
diakses lewat HP WMI BIOS GUID `5FB7F034-2C63-45E9-BE91-3D44E2C707E4`
(method `WMAA` → `HWMC`).

- `GBCO` = HP WMI Command `0x2B` (BIOS Read) — baca mode pengisian baterai.
- `SBCO` = HP WMI Command `0x2B` (BIOS Write) — set mode pengisian baterai.
- `GBCC`/`SBCC` (Command `0x1F`) hanya stub yang mengembalikan nilai `0x35`
  dan tidak menulis apa pun ke EC.

Method `GBCO`/`SBCO` berada di `\_SB.WMID` (Device `PNP0C14`).

## Detail DSDT

Lokasi file:
- `analysis/dsl/DSDT.dsl` (disassembly DSDT)
- `analysis/ssdt/SSDT*.dsl` (disassembly SSDT)

### WMI dispatch (`HWMC`)

`HWMC(Arg0, Arg1)` menerima buffer `bios_args`:

| Offset | Field | Isi |
|--------|-------|-----|
| 0x00 | signature | `0x55434553` = "SECU" |
| 0x04 | command | `0x01` READ, `0x02` WRITE |
| 0x08 | commandtype | kode perintah (untuk baterai: `0x2B`) |
| 0x0C | datasize | ukuran data input (untuk 0x2B = 4 byte) |
| 0x10 | data[4] | `BCO0 BCO1 BCO2 BCO3` |

Arg0 `HWMC` adalah method-id yang dipilih `wmi_evaluate_method` sesuai
ukuran output (`1..5`). Untuk membaca command 0x2B, kernel memakai output
4 byte (`method_id = 2`, yaitu `Arg0 == 0x02`).

`_WDG` WMID memuat GUID `5FB7F034-...` dengan object-id `"AA"` → method
`WMAA`. `WMAA` memanggil `HWMC(Arg1, Arg2)` (Arg0 adalah instance WMI,
diabaikan).

### `GBCO` — baca mode (Command 0x2B Read)

Output berisi package `{0, 4, Buffer(4)}`.
Byte 0 buffer adalah status literal dari `BST0` / state EC:

| Nilai | Arti (mapping mainline hp-wmi) |
|-------|--------------------------------|
| 0x00 | AUTO (normal, isi sampai penuh) |
| 0x01 | CHARGING (dianggap AUTO oleh driver) |
| 0x02 | FORCE_DISCHARGE (juga muncul saat murni pakai baterai) |
| 0x03 | nilai firmware lain (terlihat di DSDT, tidak dipetakan kernel) |
| 0x04 | INHIBIT |
| 0x05 | INHIBIT_SHPM |
| 0x06 | INHIBIT_EXT |
| 0xFF | tidak didukung / BTAP != 1 |

`GBCO` mengembalikan error `0x37` di `RTCC` jika `BDNC != 0`.

### `SBCO(Arg0, Arg1, Arg2, Arg3)` — set mode (Command 0x2B Write)

`Arg0` = `BCO0`; harus `0` agar `Arg1` diproses.
`Arg1` = `BCO1` = mode yang diminta.

Mapping di DSDT (`SBCO`):

| Arg1 | Aksi ke EC mailbox |
|------|--------------------|
| 0 | `BATD=0x00`, `BATC=0x3A` → AUTO |
| 1 | `BATD=0x01`, `BATC=0x3A` |
| 2 | clear `RPWR` bit0, `BATD=0x02`, `BATC=0x3A` → FORCE_DISCHARGE |
| 3 | `BATD=0x03`, `BATC=0x3A` |
| 4 | `BATD=0x04`, `BATC=0x3A` |
| 5 | `BATD=0x05`, `BATC=0x3A` → INHIBIT_CHARGE |
| 6 | `BATD=0x55`, `BATC=0x3C` |
| 7 | `BATD=0x44`, `BATC=0x3C` |

`BATC`/`BATD` adalah IndexField di `OperationRegion MAIL (SystemIO 0x500, 2)`
dengan `MIDX=0x500`, `MDTA=0x501`:
- `BATC` di index `0x82`
- `BATD` di index `0x84`

Catatan: mode 2 (`FORCE_DISCHARGE`) membersihkan bit `RPWR` (bit status AC)
dan sebaiknya tidak dipakai kecuali dipahami dampaknya. Mode yang dipakai
driver mainline hanya 0 (AUTO), 2 (FORCE_DISCHARGE), 5 (INHIBIT).

### Dukungan kernel 7.0.0-48 saat ini

Penting: source `hp-wmi.c` milik kernel Ubuntu **7.0.0-48** (dari paket
`linux-source-7.0.0` 7.0.0-48.48) **BELUM** berisi dukungan command `0x2B`
sama sekali. Modul `hp-wmi.ko` bawaan juga tidak punya string/charge code
tersebut.

Dukungan command `0x2B` baru ada di mainline Linux yang lebih baru:

- `HPWMI_BATTERY_CHARGE_MODE = 0x2b`
- Flag input write: mode ditaruh di bits 15:8 (`mode << 8`)
- Read: `val & 0xff` dipetakan ke `charge_behaviour`
- Write: `POWER_SUPPLY_CHARGE_BEHAVIOUR_AUTO` (0x00),
  `INHIBIT_CHARGE` (0x05), `FORCE_DISCHARGE` (0x02)
- Mengekspos sysfs `/sys/class/power_supply/BAT0/charge_behaviour`

Di mainline, setup ini digate oleh DMI quirk:

```c
static const struct dmi_system_id hp_wmi_charge_control_quirks[] = {
    { .matches = { DMI_MATCH(DMI_BOARD_VENDOR, "HP"), DMI_MATCH(DMI_BOARD_NAME, "8C17") } },
    { .matches = { DMI_MATCH(DMI_BOARD_VENDOR, "HP"), DMI_MATCH(DMI_BOARD_NAME, "8C15") } },
    {}
};
```

Board kita `879E` belum ada di daftar itu, sehingga walaupun charge code
di-backport, tanpa menambahkan `879E` ke quirk list maka
`hp_wmi_charge_control_setup()` langsung return dan
`/sys/class/power_supply/BAT0/charge_behaviour` tetap tidak muncul.

Solusi yang dipakai (Opsi A): backport blok charge control dari mainline ke
source `hp-wmi.c` milik 7.0.0-48, lalu tambahkan quirk board `879E`.

### SSDT

Tidak ditemukan method baterai/WMI charge control tambahan di SSDT1–SSDT10.
Semua logika charge mode ada di DSDT.

### hp-bioscfg / firmware-attributes

Driver `hp-bioscfg` ter-bind ke GUID `5FB7F034-...` (sama dengan WMI BIOS).
Interface firmware-attributes saat ini hanya memunculkan `Sure_Start` dan
satu attribute malformed; tidak ada opsi Battery Care di firmware-attributes.

## Kendala keamanan saat ini

- Secure Boot: **enabled**
- Kernel lockdown aktif (`integrity`): `/sys/kernel/debug/acpi/acpidbg`,
  `ioperm` (akses port 0x500/0x501 langsung), dan modul unsigned diblokir.
- `acpi-call-dkms` sudah di-download dan berhasil dikompilasi manual untuk
  kernel 7.0.0-48 (`kernel/acpi-call/acpi_call.ko`), tetapi belum bisa
  di-load karena unsigned.

## Rencana implementasi (opsi)

### Opsi A — Patch quirk hp-wmi (paling bersih)
Tambahkan board `879E` ke `hp_wmi_charge_control_quirks`, build modul
`hp-wmi` sebagai DKMS + sign, sehingga muncul:

```
/sys/class/power_supply/BAT0/charge_behaviour
```

Isi yang didukung (nama sysfs): `auto`, `inhibit-charge`, `force-discharge`.
Daemon userspace tinggal menulis `inhibit-charge` saat capai 80% dan `auto`
saat turun <= 40% (hysteresis 80/40).

Status implementasi Opsi A:
- `kernel/hp-wmi/hp-wmi.c`: source exact 7.0.0-48 + backport charge control +
  quirk `879E`.
- `kernel/hp-wmi/hp-wmi.ko`: hasil build (sebelum signing).
- `mok/MOK.key`, `mok/MOK.crt`, `mok/MOK.der`: MOK keypair project.
- `dist/hp-wmi.ko`: modul sudah ditandatangani dengan MOK (`CN=hp14s-batcare MOK`).
- `dist/acpi_call.ko`: ikut ditandatangani (cadangan untuk verifikasi).
- `scripts/sign_module.sh`: sign ulang modul.
- `scripts/import_mok.sh`: queue MOK ke MokNew (sudah dijalankan; menunggu
  reboot + enrollment di MokManager, password yang di-set saat import MOK (`scripts/import_mok.sh`)).
- `scripts/install_module.sh` / `uninstall_module.sh`: pasang/hapus modul
  patched di `/lib/modules/$(uname -r)/updates/hp-wmi.ko`.
- `daemon/hp14s-batcare-daemon.py`: daemon hysteresis 80/40.
- `daemon/hp14s-batcare`: CLI status/set.
- `systemd/hp14s-batcare.service`: unit systemd.
- `config/hp14s-batcare.conf`: konfigurasi default.
- `scripts/install_daemon.sh` / `uninstall_daemon.sh`: pasang/hapus daemon.

### Opsi B — acpi_call + daemon panggil SBCO/GBCO langsung
Load `acpi_call` (perlu sign/MOK juga), lalu:

```
# baca mode
echo '\_SB.WMID.GBCO' > /proc/acpi/call
cat /proc/acpi/call

# set inhibit (stop charge)
echo '\_SB.WMID.SBCO 0 5 0 0' > /proc/acpi/call
cat /proc/acpi/call

# set auto (normal charging)
echo '\_SB.WMID.SBCO 0 0 0 0' > /proc/acpi/call
cat /proc/acpi/call
```

Daemon memantau `capacity`/`status` BAT0 dan mengatur mode dengan hysteresis
80/40, plus integrasi systemd.

## Langkah berikutnya yang membutuhkan aksi user

Karena Secure Boot aktif, untuk menguji/memakai fitur ini perlu salah satu:
1. Enroll MOK key (sekali reboot, masuk MokManager) lalu modul ditandatangani
   dengan key tersebut, atau
2. Matikan Secure Boot sementara di BIOS.

Setelah itu modul bisa di-load dan method GBCO/SBCO bisa diverifikasi langsung.

## Hasil uji end-to-end (2026-12-16)

- MOK `CN=hp14s-batcare MOK` berhasil di-enroll; Secure Boot tetap enabled.
- Modul patched `hp-wmi` loaded dari
  `/lib/modules/7.0.0-48-generic/updates/hp-wmi.ko` (signer MOK project).
- Saat charger dicolok, daemon (config 80/40) membiarkan charging dari 73% ke
  80%.
- Pukul 08:45:47 daemon menulis `inhibit-charge` saat capacity 80%, log:
  `capacity=80% ac=True current=auto -> setting inhibit-charge`.
- Hasilnya: `charge_behaviour = auto [inhibit-charge] force-discharge`,
  `status = Not charging`, `charge_now` tetap `2535000` µAh selama 90+ detik
  (tidak naik ke 81%). Cutoff 80% terbukti bekerja di firmware/EC.
- Mode `auto` juga sudah terbukti bekerja (saat charger dicolok pada 73%,
  charging berjalan normal sampai 80%).
- Resume di 40% belum diuji dengan discharge nyata, tetapi logika hysteresis
  sudah diuji dan jalur tulis `auto` sudah terbukti berfungsi.
- Log pengujian lengkap: `analysis/charge_test_80.log`.

## Bug 81% setelah cabut/colok ulang & fix reassert (2026-12-16)

- Gejala: setelah charger dicabut pada 80% lalu dicolok lagi, baterai naik ke
  81% walaupun sysfs `charge_behaviour` masih terbaca `[inhibit-charge]`.
- Diagnosis: saat charger dicabut, EC/firmware melepas mode inhibit, tetapi
  cache `hp-wmi` di sysfs tetap melaporkan `inhibit-charge`. Pembacaan
  `\_SB.WMID.GBCO` via `acpi_call` saat di baterai menunjukkan mode `0x02`
  (force-discharge) sementara sysfs masih `[inhibit-charge]`. Karena daemon
  hanya membandingkan sysfs, tidak ada penulisan ulang saat charger masuk.
- Fix daemon:
  - Deteksi transisi AC offline -> online, lalu paksa tulis ulang mode yang
    diinginkan (log `(AC online: reassert)`).
  - Reassert periodik `inhibit-charge` setiap 300 detik selama AC online dan
    capacity >= stop.
- Aplikasi desktop native Rust + GTK4 (`app/`, launcher
  `id.shidqifa.Hp14sBatteryCare.desktop`, ikon `hp14s-batcare.svg`) menambah
  preset 80/40, 80/75, mode isi penuh 100% sekali via marker
  `/run/hp14s-batcare/full-charge-once`, edit stop/resume/poll, kontrol manual
  `auto`/`inhibit-charge`/`force-discharge`, status live dan log.
  Operasi root dilakukan helper `hp14s-batcare-agent` lewat Unix socket
  `/run/hp14s-batcare/control.sock` (bukan web/HTTP).
  Validasi: `1 <= resume < stop <= 100`, poll `5..3600`.
