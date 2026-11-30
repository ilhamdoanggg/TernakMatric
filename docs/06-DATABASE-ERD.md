# 06 — Database ERD & Schema Blueprint: TernakMatric

**Dokumen**: `TM-DOC-06` · **Status**: Baseline v1.0, diselaraskan 2026-11-26 · **Tanggal**: 2026-11-24

Dokumen ini merangkum desain skema fisik PostgreSQL 16+ pada [`backend/migrations/`](../backend/migrations/) (yang menggabungkan rancangan awal, modul `mod-production`/`mod-health`, seed katalog, dan *hardening* RLS).

> **Status skema**: seluruh DDL, seed global, trigger audit, dan kebijakan RLS telah disatukan ke `backend/migrations/` (`2026112401`–`2026112413`). Kamus data tersimpan di [`data/DATA_DICTIONARY.md`](data/DATA_DICTIONARY.md) dan riwayat audit di [`notes/note-4-migration-audit.md`](notes/note-4-migration-audit.md).

---

## 1. Prinsip Desain Database

1. **Primary Key UUID (`uuid`)** untuk mendukung pembuatan ID di perangkat mobile (*offline-first*).
2. **Tenant Boundary `organization_id`** pada seluruh tabel bisnis, dengan dua lapis isolasi:
   - **Composite Foreign Key** `(id, organization_id)` pada semua relasi antar-tabel tenant sehingga referensi lintas-organisasi ditolak oleh DB.
   - **PostgreSQL Row-Level Security (RLS)** aktif (`FORCE ROW LEVEL SECURITY`) dengan GUC `app.current_organization_id` yang diset via `SET LOCAL` di awal transaksi.
3. **Append-Only Ledgers**: `stock_movements`, `inventory_transaction_lines`, `financial_ledger_entries`, dan `audit_logs` dilindungi trigger `deny_ledger_mutation()` agar tidak dapat di-`UPDATE` maupun di-`DELETE`.
4. **Transaction-Maintained Projections**: `population_balances` dan `inventory_balances` diperbarui dalam transaksi yang sama dengan baris ledger disertai *row lock* (`SELECT ... FOR UPDATE`) agar saldo tidak pernah negatif.

---

## 2. Entity Relationship Diagram

### 2.1 Tenant, Farm, Enclosure & Species

```mermaid
erDiagram
    USERS ||--o{ ORGANIZATION_MEMBERS : joins
    ORGANIZATIONS ||--o{ ORGANIZATION_MEMBERS : has
    ORGANIZATION_MEMBERS ||--o{ MEMBER_ROLES : assigned
    ROLES ||--o{ MEMBER_ROLES : grants
    ORGANIZATIONS ||--o{ FARMS : owns
    FARMS ||--o{ PRODUCTION_UNITS : contains
    UNIT_TYPES ||--o{ PRODUCTION_UNITS : classifies
    PRODUCTION_SYSTEMS ||--o{ PRODUCTION_UNITS : uses
    SPECIES ||--o{ SPECIES_PRODUCTION_PROFILES : configures
    SPECIES_PRODUCTION_PROFILES ||--o{ GROWTH_STAGES : defines
    GROWTH_STAGES ||--o{ FEEDING_GUIDELINES : guides
```

### 2.2 Production, Tagging, Feeding, Environment & Health

```mermaid
erDiagram
    SPECIES ||--o{ PRODUCTION_BATCHES : classifies
    PRODUCTION_BATCHES ||--o{ BATCH_UNIT_ASSIGNMENTS : occupies
    PRODUCTION_UNITS ||--o{ BATCH_UNIT_ASSIGNMENTS : hosts
    PRODUCTION_BATCHES ||--o{ STOCK_MOVEMENTS : tracks
    PRODUCTION_BATCHES ||--|| POPULATION_BALANCES : summarizes
    PRODUCTION_BATCHES ||--o{ INDIVIDUAL_TAGS : identifies
    PRODUCTION_BATCHES ||--o{ GROWTH_SAMPLES : measures
    PRODUCTION_BATCHES ||--o{ FEEDING_RECORDS : consumes
    PRODUCTION_UNITS ||--o{ ENVIRONMENT_READINGS : monitors
    ENVIRONMENT_METRICS ||--o{ ENVIRONMENT_READINGS : defines
    PRODUCTION_BATCHES ||--o{ VACCINATION_SCHEDULES : schedules
    PRODUCTION_BATCHES ||--o{ HEALTH_RECORDS : treats
    PRODUCTION_BATCHES ||--o{ MORTALITY_RECORDS : records
    FARMS ||--o{ BIOSECURITY_LOGS : audits
```

### 2.3 Inventory, Output, Finance & Offline Sync

```mermaid
erDiagram
    WAREHOUSES ||--o{ INVENTORY_TRANSACTIONS : stores
    INVENTORY_TRANSACTIONS ||--o{ INVENTORY_TRANSACTION_LINES : contains
    FEED_PRODUCTS ||--o{ INVENTORY_TRANSACTION_LINES : itemizes
    INVENTORY_TRANSACTION_LINES ||--o| FEEDING_RECORDS : supplies
    PRODUCTION_BATCHES ||--o{ PRODUCTION_OUTPUTS : produces
    PRODUCTION_OUTPUTS ||--o{ SALE_ITEMS : sold_in
    SALES ||--o{ SALE_ITEMS : contains
    PRODUCTION_BATCHES ||--o{ EXPENSES : incurs
    USERS ||--o{ DEVICES : registers
    DEVICES ||--o{ SYNC_OPERATIONS : submits
    SYNC_OPERATIONS ||--o{ SYNC_CONFLICTS : raises
```

---

## 3. Daftar Migrasi SQLx (`backend/migrations/`)

| File Migrasi | Cakupan Tabel |
| --- | --- |
| `2026112401_init_identity_organizations.sql` | Fungsi trigger dasar, `users`, `organizations`, `plans`, `subscriptions`, `roles`, `permissions`, `role_permissions`, `organization_members`, `member_roles` |
| `2026112402_init_farm_enclosure_species.sql` | `unit_types`, `production_systems`, `farms`, `production_units`, `species`, `species_production_profiles`, `growth_stages`, `feeding_guidelines` |
| `2026112403_init_production_ledger.sql` | `production_batches`, `batch_unit_assignments`, `stock_movements`, `population_balances`, `individual_tags`, `growth_samples`, `production_outputs` |
| `2026112404_init_feeding_inventory.sql` | `warehouses`, `feed_products`, `feed_unit_conversions`, `inventory_transactions`, `inventory_transaction_lines`, `inventory_balances`, `feeding_records` |
| `2026112405_init_environment_health.sql` | `environment_metrics`, `environment_readings`, `vaccination_schedules`, `health_records`, `mortality_records`, `biosecurity_logs` |
| `2026112406_init_finance_calculation.sql` | `expense_categories`, `expenses`, `sales`, `sale_items`, `calculation_versions`, `calculation_runs`, `audit_logs` |
| `2026112407_init_offline_sync.sql` | `devices`, `sync_operations`, `sync_conflicts`, `outbox_events` |
| `2026112408_seed_catalogs.sql` | Seed global sebelum RLS hardening (tanpa `BYPASSRLS`): `roles`, `permissions`, `role_permissions`, `unit_types`, `production_systems`, `species` (39 katalog), `environment_metrics`, `plans`, `expense_categories`, dan 23 formula `calculation_versions` |
| `2026112409_rls_triggers_hardening.sql` | Guard cross-tenant (`assert_global_or_tenant_ref`), trigger *append-only* (`stock_movements`, `inventory_transaction_lines`, `production_outputs`, `audit_logs`, serta `inventory_transactions` menjaga transisi `draft`), trigger `set_created_by` & `set_updated_audit`, serta kebijakan `ENABLE` + `FORCE ROW LEVEL SECURITY` termasuk policy `SELECT` `organization_members` berbasis `current_user_id()` |
| `2026112410_system_log_archives.sql` | Tabel `system_log_archives` untuk arsip file log harian API server dan worker |
| `2026112411_worker_snapshots_outbox.sql` | Kolom `calculation_runs.snapshot_date` + indeks deduplikasi harian, `feed_products.min_stock_kg`, tracking publish/dedup `outbox_events`, serta tabel `notifications` ber-RLS |
| `2026112412_api_gaps_hardening.sql` | Kolom `idempotency_key` + indeks unik parsial (`production_outputs`, `expenses`, `sales`), `inventory_transaction_lines.direction`, `users.is_platform_admin` + RLS, `revoked_tokens`, `organization_invitations` (+ `resolve_invitation_by_token_hash`), serta seed formula `MILK_OUTPUT_FORECAST` |
| `2026112413_calculation_expansion_ecosystem.sql` | Ekspansi `calculation_runs` & 7 formula baru (`DAILY_MORTALITY_RATE`, `ESCALATION_STATUS`, `RATION_REQUIREMENT`, `FEED_STOCK_PROJECTION`, `BREAK_EVEN_PRICE`, dll.), `notification_preferences` + ekstensi channel `notifications`, `attachments`, kredensial IoT V2 pada `devices` (`resolve_iot_device_by_key_hash`), `financial_accounts` + `financial_ledger_entries`, serta modul rantai pasok hulu-hilir (`suppliers`, `supplier_catalog_items`, `group_buying_pools`, `purchase_orders`, `purchase_order_items`, `buyers`, `harvest_listings`, `offtake_offers`) |

Detail kontrak tiap kolom tersedia pada [`backend/migrations/`](../backend/migrations/) dan [`data/DATA_DICTIONARY.md`](data/DATA_DICTIONARY.md). File migrasi bersifat immutable setelah di-apply; penambahan schema berikutnya dibuat sebagai file `2026112414_...`.
