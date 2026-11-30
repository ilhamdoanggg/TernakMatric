# TernakMatric

Smart Animal Production Management Platform — SaaS multi-tenant untuk ikan, unggas, babi, kambing, sapi, dan ternak lainnya.

## Struktur Workspace

- [`docs/`](docs/): Seluruh dokumentasi produk & arsitektur terpusat — [`indeks dokumentasi`](docs/README.md), `01..12`, [`ADR`](docs/decisions/), [`catatan desain & audit`](docs/notes/), serta [`kamus data & ERD`](docs/data/)
- [`backend/`](backend/): Rust Cargo Workspace (Axum + SQLx + Utoipa modular monolith, seluruh SQL schema & seed di [`backend/migrations/`](backend/migrations/), API server, background worker)
- [`deploy/`](deploy/): Runner migrasi database dan provisioning role aplikasi non-superuser ([`deploy/README.md`](deploy/README.md))
- [`packages/api-contracts/`](packages/api-contracts/): Spesifikasi OpenAPI dari Utoipa dan TypeScript API client ([`packages/api-contracts/README.md`](packages/api-contracts/README.md))
- [`apps/web/`](apps/web/): Dashboard analitik berbasis Vue 3 SSR + TypeScript (Vite + Tailwind) dengan arsitektur terpisah: `types/`, `services/`, `stores/`, `components/`, `features/`, dan `views/`
- [`apps/mobile/`](apps/mobile/): Aplikasi mobile field input offline-first (Flutter + SQLite) ([`apps/mobile/README.md`](apps/mobile/README.md))
- [`.agents/`](.agents/): Skill dan workflow runbook untuk coding agent (referensi aturan utama di [`AGENTS.md`](AGENTS.md))

Status: fondasi produk, schema tergabung (`2026112401`–`2026112410`), dan backend sudah terbentuk. Status *production-readiness* migrasi tercatat di [`docs/notes/note-4-migration-audit.md`](docs/notes/note-4-migration-audit.md).

## Perintah Cepat

Perintah berikut dijalankan dari root repository. Perintah `docker compose`, `cargo`, dan `npm --prefix` di bawah ini sama untuk **Linux/macOS (`bash`/`zsh`)** dan **Windows (`PowerShell`)**, kecuali yang diberi catatan khusus OS.

### Setup Environment

Linux / macOS (`bash`/`zsh`):

```bash
cp .env.example .env
cp apps/web/.env.example apps/web/.env
```

Windows (`PowerShell`):

```powershell
Copy-Item .env.example .env
Copy-Item apps/web/.env.example apps/web/.env
```

Catatan penting di `.env`:
- `POSTGRES_USER` (`ternakmatric_migrator`): pemilik tabel, dipakai **hanya** saat menjalankan migrasi.
- `DATABASE_URL` memakai `APP_DB_USER` (`ternakmatric_app`): role aplikasi non-superuser (`NOSUPERUSER NOBYPASSRLS`) agar kebijakan keamanan multi-tenant PostgreSQL RLS benar-benar aktif pada `api-server` dan `worker`.
- `APP_LOG_DIR` (opsional, default `logs`): lokasi folder penyimpanan berkas log harian (`tanggal-bulan-tahun.log`).

### Database Lokal (PostgreSQL 16 + Migrasi)

#### Opsi A — Menggunakan Docker Compose *(Direkomendasikan)*

```bash
docker compose up -d postgres
docker compose run --rm db-migrate
```

`db-migrate` menjalankan [`deploy/db/run-migrations.sh`](deploy/db/run-migrations.sh) yang mengeksekusi seluruh file SQL di [`backend/migrations/`](backend/migrations/) (`2026112401`–`2026112410`) secara berurutan ke `public.schema_migrations` (migrasi yang sudah terpasang otomatis di-*skip*) lalu menjalankan [`deploy/db/init-app-role.sql`](deploy/db/init-app-role.sql) untuk mem-provision role aplikasi `ternakmatric_app`.

#### Opsi B — Tanpa Docker (PostgreSQL 16 Lokal via `psql`)

Pastikan database `ternakmatric` dan user `ternakmatric_migrator` sudah dibuat di PostgreSQL lokal.

Linux / macOS (`bash`/`zsh`):

```bash
export PGHOST=localhost PGPORT=5432 PGDATABASE=ternakmatric PGUSER=ternakmatric_migrator PGPASSWORD=ternakmatric_migrator_dev

for f in backend/migrations/*.sql; do
  psql --single-transaction -v ON_ERROR_STOP=1 -f "$f"
done

psql --single-transaction -v ON_ERROR_STOP=1 \
  -v app_user=ternakmatric_app \
  -v app_password=ternakmatric_app_dev \
  -f deploy/db/init-app-role.sql
```

Windows (`PowerShell`):

```powershell
$env:PGPASSWORD = "ternakmatric_migrator_dev"

Get-ChildItem backend/migrations/*.sql | Sort-Object Name | ForEach-Object {
  psql -h localhost -p 5432 -U ternakmatric_migrator -d ternakmatric --single-transaction -v ON_ERROR_STOP=1 -f $_.FullName
}

psql -h localhost -p 5432 -U ternakmatric_migrator -d ternakmatric --single-transaction -v ON_ERROR_STOP=1 `
  -v app_user="ternakmatric_app" `
  -v app_password="ternakmatric_app_dev" `
  -f deploy/db/init-app-role.sql
```

> **Catatan:** Jangan mencampur `cargo sqlx migrate run` dengan `run-migrations.sh` pada database yang sama karena keduanya memakai tabel pelacak berbeda (`_sqlx_migrations` vs `public.schema_migrations`).

### Backend Rust

#### Menjalankan Backend (`api-server` & `worker`)

Jalankan dari **root repository** agar `.env` di root terbaca otomatis:

```bash
# Terminal 1 — HTTP API Server (default http://localhost:8080)
cargo run --manifest-path backend/Cargo.toml -p api-server

# Terminal 2 — Background Worker (snapshot harian, pengingat vaksin, & arsip log ke DB)
cargo run --manifest-path backend/Cargo.toml -p worker
```

Verifikasi cepat saat `api-server` berjalan:
- Health check: `curl http://localhost:8080/health`
- Spesifikasi OpenAPI: `http://localhost:8080/api-docs/openapi.json`

#### Format, Lint & Test

```bash
cargo fmt --manifest-path backend/Cargo.toml --all
cargo clippy --manifest-path backend/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path backend/Cargo.toml --workspace
```

### Kontrak API (`packages/api-contracts`)

```bash
npm --prefix packages/api-contracts run gen:openapi
npm --prefix packages/api-contracts run gen:ts
npm --prefix packages/api-contracts run typecheck
```

### Web Dashboard (`apps/web`)

```bash
npm --prefix apps/web install
npm --prefix apps/web run typecheck
npm --prefix apps/web run build
npm --prefix apps/web run dev
```

Menjalankan hasil build produksi (`preview`):

```bash
# Linux / macOS (bash/zsh)
npm --prefix apps/web run preview
```

```powershell
# Windows (PowerShell)
$env:NODE_ENV = "production"
node apps/web/server.mjs
```

### Mobile App (`apps/mobile` — Flutter)

Linux / macOS (`bash`/`zsh`):

```bash
(
  cd apps/mobile
  flutter pub get
  flutter analyze
  flutter test
  flutter run --dart-define-from-file=.env.example
)
```

Windows (`PowerShell`):

```powershell
Push-Location apps/mobile
flutter pub get
flutter analyze
flutter test
flutter run --dart-define-from-file=.env.example
Pop-Location
```

---

## Logging, Monitoring & Database Archive

Backend TernakMatric dilengkapi sistem logging harian dan dashboard realtime:

1. **Daily Rolling Log File**:
   - Berkas log berotasi otomatis setiap hari dengan format nama `tanggal-bulan-tahun.log` (contoh: `27-11-2026.log`).
   - Lokasi folder log dapat dikustomisasi via environment variable `APP_LOG_DIR` atau `LOG_DIR` (default: `logs/`).
2. **Database Archive Tracking (`system_log_archives`)**:
   - Metadata berkas log (tanggal, service, path, ukuran byte, jumlah baris, checksum, dan status) dicatat di PostgreSQL melalui migrasi `2026112410_system_log_archives.sql`.
   - Disinkronkan secara otomatis oleh background `worker` dan dapat disinkronkan manual via endpoint `POST /api/v1/system/logs/sync`.
3. **Realtime Log Stream (SSE)**:
   - Endpoint `GET /api/v1/system/logs/stream` menyediakan streaming log realtime Server-Sent Events untuk operator/admin (`ORG_OWNER` / `ORG_ADMIN`).
4. **Web Dashboard (`/logs`)**:
   - Tampilan live console log realtime (`LiveLogTerminal`), daftar arsip berkas database (`LogArchiveList`), dan modal viewer pembaca isi berkas log (`LogContentModal`).
   - Kode tersusun rapi dengan pemisahan tanggung jawab: `src/types/`, `src/services/`, dan `src/stores/`.

