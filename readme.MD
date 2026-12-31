# Monitoring KP

Aplikasi desktop **Monitoring Harian Kerja Praktek (KP)** PENS, dibuat dengan Rust dan `egui`, dilengkapi server lokal **Monitoring API**.

## Fitur

- Login CAS PENS (`online.mis.pens.ac.id`)
- Isi, lihat, dan hapus logbook per minggu di MIS PENS
- Unggah PDF progres (maks. 1 MB) dan foto JPG (maks. 500 KB)
- Lihat foto, unduh file progres, dan pratinjau lembar cetak
- Catatan mingguan dari portal
- Profil / identitas KP
- **Monitoring Cepat**: tampilan read-only tanpa login CAS

## Kebutuhan

| Kebutuhan | Keterangan |
|---|---|
| OS | Windows 10/11 (pemilih file memakai PowerShell, buka folder memakai Explorer) |
| Rust | Toolchain stable terbaru dengan dukungan edition 2024, target MSVC |
| C++ Build Tools | Visual Studio Build Tools, workload **Desktop development with C++** |
| Internet | Untuk mengunduh dependency saat build pertama dan mengakses portal PENS |

### Instalasi

1. Pasang [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) dan pilih **Desktop development with C++**.
2. Pasang Rust lewat [rustup.rs](https://rustup.rs).
3. Buka PowerShell baru, lalu cek:

```powershell
rustc --version
cargo --version
```

## Mulai Cepat

```powershell
git clone -b v2 https://github.com/Alteza7/monitoringkpdotcom.git
cd monitoringkpdotcom
cargo build --bins
cargo run
```

Jalankan perintah dari **folder root project**, karena path `data/...` dan file env dibaca relatif terhadap folder tersebut.

Build pertama bisa memakan beberapa menit, karena dependency dikompilasi dengan `opt-level = 3`.

`cargo run` otomatis menyalakan `monitoring_api` bila alamat API mengarah ke localhost dan port-nya belum aktif. Server itu dimatikan lagi saat aplikasi ditutup.

## Konfigurasi

### File env backend

Buat `mis.backend.env` di root project. Server membaca file pertama yang ditemukan dari `mis.backend.env`, `backend.env`, lalu `.env`.

```env
# Akun yang disinkronkan (nomor 1, 2, dst.)
PENS_ACCOUNT_1_EMAIL=email_kamu
PENS_ACCOUNT_1_PASSWORD=password_kamu

# Opsional (nilai di bawah adalah default)
MONITORING_API_BIND=127.0.0.1:8787
MONITORING_API_DB=data/monitoring_api.sqlite3
MONITORING_SYNC_INTERVAL_SECS=900
PENS_LOGBOOK_YEAR=2026
PENS_LOGBOOK_SEMESTER=2
PENS_LOGBOOK_MAX_WEEK=24

# Opsional: mengaktifkan POST /api/v1/admin/sync
# MONITORING_SYNC_TOKEN=token_acak_yang_panjang
```

Jika server berada di alamat lain, set `MONITORING_API_URL` untuk aplikasi desktop (default `http://127.0.0.1:8787`).

### Profil KP

Buat `data/profil.json`. Data dipilih sesuai NRP akun yang login.

```json
{
  "mahasiswa": [
    {
      "nama": "Nama Mahasiswa",
      "nrp": "0000000000",
      "pembimbing_pens": "Nama Pembimbing PENS",
      "pembimbing_perusahaan": "Nama Pembimbing Perusahaan",
      "tempat_kp": "Nama Perusahaan",
      "tanggal_mulai": "2026-12-28",
      "tanggal_selesai": "2027-06-11",
      "tahun_ajaran": "2026/2027",
      "semester": "Genap"
    }
  ]
}
```

### Periode akademik

Periode yang dipakai aplikasi desktop ditulis langsung di `src/portal/types.rs` (`LOGBOOK_PORTAL_YEAR`, `LOGBOOK_PORTAL_SEMESTER`, `LOGBOOK_ACADEMIC_CONTEXT`). Ubah saat ganti semester, lalu compile ulang. Backend memakai `PENS_LOGBOOK_YEAR` dan `PENS_LOGBOOK_SEMESTER`.

## Compile

```powershell
cargo check --bins              # cek error tanpa menghasilkan exe
cargo build --bins              # debug: target\debug\
cargo build --release --bins    # rilis: target\release\
cargo test                      # unit test
```

Menjalankan hasil rilis dari root project:

```powershell
.\target\release\monitoringkpdotcom.exe
```

Jika memindahkan aplikasi ke folder lain, letakkan `monitoringkpdotcom.exe` dan `monitoring_api.exe` berdampingan, sertakan folder `data`, dan jalankan dari folder yang berisi `data`. **Jangan sertakan file env berisi password.**

## Menjalankan Terpisah

Terminal 1 (server):

```powershell
cargo run --bin monitoring_api -- --env-file mis.backend.env
```

Terminal 2 (aplikasi):

```powershell
cargo run
```

## Probe CLI (opsional)

Untuk menguji login dan pengambilan data tanpa GUI. Set `PENS_EMAIL` dan `PENS_PASSWORD` (misalnya di `.env`), lalu:

```powershell
cargo run --bin pens_auth_probe
cargo run --bin pens_data_probe
```

## Monitoring API

| Method | Path | Fungsi |
|---|---|---|
| GET | `/api/v1/health` | Status server |
| GET | `/api/v1/monitoring/overview` | Ringkasan mahasiswa dan logbook |
| GET | `/api/v1/monitoring/announcements` | Pengumuman |
| GET | `/api/v1/monitoring/students/{nrp}/logbooks` | Riwayat logbook |
| POST | `/api/v1/admin/sync` | Sync manual (perlu token) |

## Struktur Project

```
src/
├── main.rs          # entry point aplikasi desktop
├── lib.rs
├── api/             # klien Monitoring API & launcher server
├── core/            # model, validasi, tipe bersama
├── portal/          # login CAS, request, parser HTML, file
├── storage/         # SQLite & repository lokal
├── ui/              # tampilan egui (app/, auth, monitor, tema)
└── bin/             # monitoring_api dan probe CLI
data/                # database, profil, file unduhan
```

## Troubleshooting

| Gejala | Solusi |
|---|---|
| `linker link.exe not found` | Pasang C++ Build Tools, lalu buka terminal baru |
| `Access is denied` saat build | Tutup aplikasi dan proses `monitoring_api.exe` yang masih berjalan |
| Gagal bind port 8787 | Ada server lain yang aktif, atau ubah `MONITORING_API_BIND` dan `MONITORING_API_URL` |
| Profil kosong (`—`) | Cek `data/profil.json`, NRP-nya, lalu login ulang |
| Sesi habis | Login ulang (batas tidak aktif 30 menit) |

## Keamanan

- Jangan commit file env, database, atau data pribadi. Contoh `.gitignore`:

```gitignore
/target
.env
*.env
/data/*.sqlite3*
/data/profil.json
/data/mock_db*
/data/portal_files/
```

- Aplikasi desktop juga membaca `PENS_ACCOUNT_*` dari file env untuk fitur login cepat. Jangan bagikan file env bersama aplikasi.