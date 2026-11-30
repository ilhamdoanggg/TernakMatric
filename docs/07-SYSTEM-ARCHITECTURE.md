# 07 — System Architecture: TernakMatric

**Dokumen**: `TM-DOC-07` · **Status**: Baseline v1.0 · **Tanggal**: 2026-11-24

---

## 1. Pilihan Gaya Arsitektur: Modular Monolith di Rust

TernakMatric dibangun sebagai **Modular Monolith** menggunakan satu **Rust Cargo Workspace** (`backend/`). Pilihan ini menjaga batas domain tetap ketat antar-crate sambil mempertahankan kesederhanaan deployment (1 binary API server + 1 binary worker + 1 database PostgreSQL).

```mermaid
flowchart LR
    Web["Web Dashboard (Vue 3 + TS)"] --> API["api-server (Axum + Utoipa)"]
    Mobile["Mobile App (Flutter + SQLite)"] -->|Sync Push & Pull| API
    IoT["IoT Gateway V2 (HTTP Webhook)"] -.-> API

    API --> Auth["infra-auth (JWT, RBAC, Idempotency)"]
    API --> DB["infra-db (SQLx PgPool + RLS Context)"]
    API --> Domain["mod-* Domain Crates"]
    Domain --> Calc["mod-calculation (Pure Engine)"]
    Domain --> DB
    DB --> PG[("PostgreSQL 16 (RLS + Ledger)")]

    Worker["worker (Tokio Scheduler)"] --> DB
    Worker --> Calc
    API -->|Generate OpenAPI| Contracts["packages/api-contracts (TS Client)"]
    Contracts --> Web
    Contracts --> Mobile
```

---

## 2. Struktur Backend Workspace & Ketergantungan Antar-Crate

Aturan arah ketergantungan (*dependency rule*):
1. `shared-kernel` dan `mod-calculation` **tidak boleh** bergantung pada `sqlx`, `axum`, atau crate I/O jaringan.
2. `infra-db` dan `infra-auth` hanya bergantung pada `shared-kernel` dan pustaka infrastruktur (`sqlx`, `axum`, `jsonwebtoken`).
3. Modul bisnis (`mod-tenant`, `mod-enclosure`, `mod-species`, `mod-production`, `mod-feeding`, `mod-environment`, `mod-health`, `mod-finance`, `mod-analytics`, `mod-notifications`, `mod-attachments`, `mod-linkage`, `mod-sync`) bergantung pada `shared-kernel`, `infra-db` (+ `infra-outbox`), `infra-auth`, dan `mod-calculation` sesuai kebutuhan—tanpa akses silang atau ketergantungan siklik antar crate `mod-*`.
4. `bins/api-server` merangkai router Axum, state aplikasi, dan dokumen OpenAPI `utoipa` gabungan seluruh modul.
5. `bins/worker` menjalankan tugas latar belakang periodik terjadwal terpisah:
   - **Daily Snapshot** (`snapshots.rs`, terdeduplikasi harian via `snapshot_date`): menghitung dan menyimpan `calculation_runs` harian untuk biomassa, populasi, SR/MR, `daily_mortality_rate`, `escalation_status`, `ration_requirement`, `feeding_variance`, ADG/SGR, FCR, *egg rate*, *milk yield*, HPP, profitabilitas, `break_even_price`, forecast panen (H-14), serta utilisasi kapasitas kandang/kolam multi-unit memakai `parameter_version` profil spesies.
   - **Vaccination Reminder & Alert Engine** (`alerts.rs`): mendeteksi jadwal vaksin jatuh tempo (H-3, H-1, H-0, overdue), lonjakan mortalitas (`evaluate_mortality_spike`), pembacaan lingkungan di luar rentang profil spesies (`evaluate_environment_reading`), proyeksi reorder point stok pakan/perlengkapan (`compute_feed_stock_projection`), serta lot kedaluwarsa dan menerbitkan alert terdeduplikasi ke `outbox_events`.
   - **Ledger Reconciliation** (`reconciliation.rs`): merekonsiliasi `stock_movements` vs `population_balances` serta `inventory_transaction_lines` vs `inventory_balances`.
   - **Offline Sync Queue** (`sync_worker.rs`): memproses antrean `sync_operations` berstatus `pending` dengan pemeriksaan RBAC perangkat.
   - **Outbox Dispatcher** (`outbox.rs`): mendistribusikan event belum terbit ke `notifications` (`in_app` + `pg_notify`, serta `webhook`/`email`/`push`/`whatsapp` sesuai `notification_preferences` & URL gateway terkonfigurasi) lalu mengisi `outbox_events.published_at`.

---

## 3. Strategi Keamanan & Isolasi Multi-Tenant

Lihat [ADR 001](decisions/001-tenant-boundary.md):
1. Client mengirimkan JWT yang memuat `user_id`. Tenant aktif (`organization_id`) divalidasi terhadap tabel `organization_members` dengan status `active` serta izin RBAC dari `member_roles` + `role_permissions`.
2. Sebelum query bisnis dijalankan, `infra-db::OrganizationContext::begin_tx` mengeksekusi:
   ```sql
   SELECT set_config('app.current_organization_id', $1, true);
   ```
   (`SET LOCAL` di dalam transaksi agar aman untuk *connection pooling*).
3. Role PostgreSQL yang dipakai oleh aplikasi wajib bukan `superuser`, bukan owner tabel, dan tidak memiliki atribut `BYPASSRLS`.

---

## 4. Arsitektur Offline-First Mobile & Sinkronisasi

Lihat [ADR 002](decisions/002-offline-sync.md):
- **Client (`apps/mobile`)**:
  - Data master dan catatan operasional disimpan lokal di SQLite (`lib/storage/`).
  - Mutasi offline dimasukkan ke tabel antrean lokal (`lib/sync/`) sebagai command dengan `client_operation_id` (UUID v4 yang dibuat sekali di perangkat) dan `base_version`.
  - Kebijakan & layar resolusi konflik (`lib/offline/`) menampilkan command berstatus `conflict` atau `rejected` beserta snapshot server.
- **Server (`infra-auth` + endpoint `/api/v1/sync/*`)**:
  - `POST /api/v1/sync/push` memproses setiap command secara idempoten dengan constraint unik `(organization_id, device_id, client_operation_id)`.
  - Jika `base_version` lebih kecil dari versi server saat ini, transaksi ditolak ke `sync_conflicts` tanpa menimpa data server.
  - Untuk ledger stok, inventory, output, dan keuangan, kebijakan `client_wins` dilarang oleh constraint database dan domain validator.
  - `GET /api/v1/sync/pull?cursor=<id>` mengembalikan delta perubahan dari `outbox_events`.

---

## 5. Kontrak API Otomatis (`packages/api-contracts`)

1. Setiap handler dan DTO di `crates/mod-*` menggunakan anotasi `utoipa::ToSchema` dan `#[utoipa::path(...)]`.
2. `api-server --export-openapi` mengekspor spesifikasi OpenAPI 3.1 ke `packages/api-contracts/openapi/ternakmatric.v1.json`.
3. Paket `@ternakmatric/api-contracts` menyediakan tipe TypeScript dan client HTTP terketik untuk `apps/web`, sedangkan `apps/mobile` (Flutter) mengonsumsi skema OpenAPI yang sama melalui model Dart di `apps/mobile/lib/core/api/`.
