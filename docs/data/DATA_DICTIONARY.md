# TernakMatric — Kamus Data (Inventaris Tabel)

Sumber kebenaran untuk tipe kolom dan constraint adalah SQL migrasi, bukan dokumen ini. Dokumen ini menjelaskan **tujuan dan kepemilikan** tiap tabel.

> **Status**: selaras dengan [`../../backend/migrations/`](../../backend/migrations/) (`2026112401`–`2026112413`), termasuk tabel ekosistem (`notification_preferences`, `attachments`, `financial_accounts`, `financial_ledger_entries`, dan rantai pasok hulu-hilir). Gambaran relasi tersedia di [`../06-DATABASE-ERD.md`](../06-DATABASE-ERD.md) dan [`ERD.md`](ERD.md); riwayat audit di [`../notes/note-4-migration-audit.md`](../notes/note-4-migration-audit.md).

## Identitas dan SaaS

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `users` | Global | Identitas login, profil, dan flag `is_platform_admin` |
| `revoked_tokens` | Global | Daftar `jti` JWT yang dicabut saat logout beserta waktu kedaluwarsa |
| `organizations` | Global | Batas tenant |
| `organization_members` | Tenant | Keanggotaan (`active`, `invited`, `suspended`) dan status undangan |
| `organization_invitations` | Tenant | Token undangan ter-hash (`token_hash`) dan role target untuk onboarding `/auth/accept-invite` |
| `roles` | Global/tenant | Definisi peran sistem atau custom |
| `permissions` | Global | Katalog izin |
| `role_permissions` | Global/tenant | Pemetaan peran ke izin |
| `member_roles` | Tenant | Peran yang diberikan kepada anggota organisasi |
| `plans` | Global | Definisi dan batas paket langganan |
| `subscriptions` | Tenant | Siklus hidup langganan organisasi |

## Farm, unit produksi, dan species

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `farms` | Tenant | Lokasi/lapangan fisik |
| `unit_types` | Global | Katalog unit generik: kolam, kandang, cage, pasture, hive, dll. |
| `production_systems` | Global | Katalog sistem produksi generik |
| `production_units` | Tenant | Unit fisik pemeliharaan dengan kapasitas dan dimensi opsional |
| `species` | Global/tenant | Species bawaan dan custom beserta kategori |
| `species_production_profiles` | Tenant | Parameter berversi per species/sistem pada `parameters jsonb` |
| `growth_stages` | Tenant | Rentang berat/umur per profil produksi |
| `feeding_guidelines` | Tenant | Rekomendasi pakan per tahap pertumbuhan |

## Produksi

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `production_batches` | Tenant | Satu siklus produksi untuk species apa pun |
| `batch_unit_assignments` | Tenant | Okupansi batch di unit produksi dalam rentang waktu tertentu |
| `stock_movements` | Tenant | Ledger populasi ternak bersifat append-only |
| `population_balances` | Tenant | Proyeksi populasi yang dipelihara dalam transaksi |
| `individual_tags` | Tenant | Identitas individu (`ear_tag`, `rfid`, silsilah) |
| `mortality_records` | Tenant | Catatan detail kematian/cull |
| `growth_samples` | Tenant | Sampel jumlah, berat, dan panjang opsional |
| `environment_metrics` | Global | Katalog metrik: air, udara, tanah, kandang, pakan |
| `environment_readings` | Tenant | Pengukuran manual/IoT dengan satuan eksplisit |
| `vaccination_schedules` | Tenant | Jadwal & status vaksinasi batch |
| `health_records` | Tenant | Observasi, dugaan penyakit, dan perawatan |
| `biosecurity_logs` | Tenant | Catatan sanitasi, disinfeksi, karantina, dan kontrol akses |
| `feeding_records` | Tenant | Pakan aktual yang diberikan ke batch |

## Inventory

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `warehouses` | Tenant | Lokasi gudang/penyimpanan |
| `feed_products` | Tenant | SKU pakan dan atribut produk |
| `feed_unit_conversions` | Tenant | Faktor konversi ke satuan kanonik |
| `inventory_transactions` | Tenant | Header transaksi masuk, keluar, transfer, dan penyesuaian |
| `inventory_transaction_lines` | Tenant | Kuantitas, satuan, biaya, lot, dan referensi batch |
| `inventory_balances` | Tenant | Proyeksi saldo inventory yang dipelihara dalam transaksi |

## Output dan keuangan

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `production_outputs` | Tenant | Daging, telur, susu, fry, cull, offspring, dan output lainnya |
| `expense_categories` | Global/tenant | Katalog kategori biaya |
| `expenses` | Tenant | Catatan biaya (+ opsional `financial_account_id`) |
| `sales` | Tenant | Header penjualan (+ opsional `financial_account_id`) |
| `sale_items` | Tenant | Kuantitas, satuan, dan harga output yang terjual |
| `financial_accounts` | Tenant | Rekening kas, bank, dan e-wallet operasional organisasi |
| `financial_ledger_entries` | Tenant | Ledger mutasi rekening operasional bersifat append-only |
| `calculation_versions` | Global | Versi dan definisi rumus |
| `calculation_runs` | Tenant | Snapshot input/hasil untuk reproduktibilitas |
| `audit_logs` | Tenant | Aktor, aksi, entitas, dan snapshot sebelum/sesudah |

## Rantai pasok hulu dan akses pasar

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `suppliers` | Tenant | Direktori pemasok pakan, bibit/benih, vitamin, dan peralatan |
| `supplier_catalog_items` | Tenant | SKU item penawaran pemasok dengan MOQ dan harga indikatif |
| `group_buying_pools` | Tenant | Agregasi pembelian kolektif peternak/pembudidaya per wilayah |
| `purchase_orders` | Tenant | Header PO pengadaan input terhubung ke gudang dan rekening |
| `purchase_order_items` | Tenant | Detail item pesanan PO beserta informasi lot/kedaluwarsa |
| `buyers` | Tenant | Direktori pembeli / offtaker (pengepul, koperasi, RPH, horeca) |
| `harvest_listings` | Tenant | Jadwal ketersediaan panen batch dengan pembanding HPP |
| `offtake_offers` | Tenant | Penawaran pembelian panen yang dapat diterima dan dieksekusi ke penjualan |

## Sinkronisasi offline, perangkat IoT & notifikasi

| Tabel | Cakupan | Tujuan |
| --- | --- | --- |
| `devices` | Tenant | Perangkat web/mobile dan sensor IoT (`unit_id`, `api_key_hash`) |
| `sync_operations` | Tenant | Antrean mutasi klien yang idempoten dan hasil pemrosesannya |
| `sync_conflicts` | Tenant | Konflik update usang dan riwayat resolusinya |
| `outbox_events` | Tenant | Change feed untuk respons sinkronisasi dan dispatcher notifikasi |
| `notifications` | Tenant | Kotak notifikasi hasil dispatch worker (`in_app`, `webhook`, `email`, `push`, `whatsapp`) |
| `notification_preferences` | Tenant | Preferensi kanal dan ambang severitas notifikasi per user / organisasi |
| `attachments` | Tenant | Metadata & indeks lampiran foto/dokumen lokal maupun eksternal |
| `system_log_archives` | Global/tenant | Metadata arsip file log harian `api-server` dan `worker` |

## Semantik kolom penting

- Kuantitas selalu membawa satuan eksplisit: `quantity`, `unit`, `capacity_value`, `capacity_unit`, `metric_value`, `unit`.
- Nilai husbandry spesifik species berada di `species_production_profiles.parameters`, bukan di kolom generik.
- Waktu kejadian memakai `timestamptz`; tanggal bisnis seperti `start_date` memakai `date`.
- `organization_id` adalah batas keamanan, bukan sekadar kolom pelaporan.
- `base_version` pada operasi sinkronisasi adalah versi entitas terakhir yang dilihat klien; server wajib membandingkannya dengan versi server saat ini.
- `client_operation_id` dibuat di perangkat dan tetap sama saat retry.
- `input_snapshot` dan `result_snapshot` menyimpan input dan output kalkulasi secara persis.
- Kolom `idempotency_key` (+ indeks unik parsial per tenant) pada `batches`, `stock_movements`, `production_outputs`, `feeding_records`, `mortalities`, `expenses`, dan `sales` menjaga operasi mutasi tetap idempoten saat retry.
- `inventory_transaction_lines.direction` (`'in'` | `'out'`) membedakan arah pergerakan kuantitas pada transaksi `adjustment` naik/turun maupun `transfer` antar gudang.
- Ledger inventory, populasi, dan output dikoreksi dengan event reversal/adjustment, bukan `UPDATE`/`DELETE` destruktif.
- Resolusi konflik `client_wins` dilarang untuk entitas stok, inventory, output, dan keuangan.
