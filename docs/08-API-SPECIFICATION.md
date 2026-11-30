# 08 — API Specification: TernakMatric

**Dokumen**: `TM-DOC-08` · **Status**: Baseline v1.0 · **Tanggal**: 2026-11-24

Seluruh endpoint REST berada di bawah prefix `/api/v1` (kecuali `/health` dan `/api-docs/openapi.json`). Spesifikasi OpenAPI mesin-terbaca dihasilkan oleh Utoipa di `packages/api-contracts/openapi/`.

---

## 1. Konvensi Umum

- **Autentikasi**: `Authorization: Bearer <jwt_token>`
- **Konteks Tenant**: `X-Organization-Id: <uuid>` (diverifikasi ulang terhadap `organization_members` di backend; tidak pernah dipercaya mentah tanpa verifikasi membership)
- **Idempotency**: Header `Idempotency-Key: <uuid>` dan/atau field JSON `idempotency_key` (header diprioritaskan; keduanya harus identik jika dikirim bersamaan) wajib untuk operasi mutasi batch, pergerakan populasi, output produksi, pemberian pakan, transaksi gudang, mortalitas, biaya/penjualan, serta `sync_operations.client_operation_id`
- **Format Error Standar**:
  ```json
  {
    "code": "CAPACITY_EXCEEDED",
    "message": "Total occupancy exceeds enclosure maximum capacity",
    "details": { "enclosure_id": "...", "requested": 1200, "available": 800 }
  }
  ```

---

## 2. Daftar Endpoint per Modul

### Health & OpenAPI
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/health` | Health check API & koneksi pool DB (`200 ok` / `503 degraded`) |
| `GET` | `/api-docs/openapi.json` | Dokumen OpenAPI 3.1 hasil generate Utoipa |

### `mod-tenant` — Auth, Organisasi, Staf, Paket & Platform Admin
| Method | Path | Deskripsi |
| --- | --- | --- |
| `POST` | `/api/v1/auth/register` | Registrasi akun user baru & terbitkan access + refresh JWT |
| `POST` | `/api/v1/auth/login` | Login & dapatkan access + refresh JWT |
| `POST` | `/api/v1/auth/refresh` | Tukar *refresh JWT* valid menjadi pasangan access + refresh JWT baru (memverifikasi status `users.status = 'active'` & `revoked_tokens`) |
| `POST` | `/api/v1/auth/logout` | Cabut token JWT saat ini (`jti` dicatat ke `revoked_tokens`) |
| `POST` | `/api/v1/auth/accept-invite` | Terima undangan keanggotaan organisasi berdasarkan token undangan |
| `GET` | `/api/v1/organizations` | Daftar organisasi yang diikuti user |
| `POST` | `/api/v1/organizations` | Buat organisasi tenant baru (otomatis mendaftarkan langganan `FREE`) |
| `GET` | `/api/v1/organizations/{id}/members` | Daftar anggota & role organisasi |
| `POST` | `/api/v1/organizations/{id}/members` | Undang / tambah staf (`invited` bila user baru / `active` bila sudah terdaftar) & tetapkan role (mematuhi kuota `max_users`) |
| `GET` | `/api/v1/farms` | Daftar farm pada organisasi aktif |
| `POST` | `/api/v1/farms` | Buat farm baru (mematuhi kuota `max_farms`) |
| `PATCH` | `/api/v1/farms/{id}` | Perbarui data farm (mengisi `updated_at`/`updated_by` & `audit_logs`) |
| `GET` | `/api/v1/audit-logs` | Riwayat perubahan entitas (`actor_user_id`, `before_data`, `after_data`, `occurred_at`) |
| `GET` | `/api/v1/plans` | Daftar katalog paket langganan & batas fitur/kuota |
| `GET` | `/api/v1/subscriptions/current` | Detail paket & status langganan organisasi aktif |
| `POST` | `/api/v1/admin/plans` | Buat paket langganan baru *(khusus Platform Super Admin)* |
| `GET` | `/api/v1/admin/subscriptions` | Daftar langganan seluruh organisasi *(khusus Platform Super Admin)* |
| `PUT` | `/api/v1/admin/organizations/{id}/subscription` | Tetapkan / ubah paket & status langganan organisasi *(khusus Platform Super Admin)* |

### `mod-enclosure` — Kandang, Kolam & Kapasitas
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/unit-types` | Katalog tipe unit produksi (`water`, `land`, `cage`, `pasture`, `hive`, `other`) |
| `POST` | `/api/v1/admin/unit-types` | Tambah katalog tipe unit produksi *(khusus Platform Super Admin)* |
| `GET` | `/api/v1/production-systems` | Katalog sistem produksi (`TRADITIONAL`, `INTENSIVE`, `BIOFLOC`, `RAS`, dll.) |
| `GET` | `/api/v1/enclosures` | Daftar enclosure (`production_units`) per farm |
| `POST` | `/api/v1/enclosures` | Buat enclosure (kolam/kandang/cage/hive) beserta dimensi/kapasitas |
| `GET` | `/api/v1/enclosures/{id}` | Detail enclosure + okupansi batch aktif saat ini |
| `PATCH` | `/api/v1/enclosures/{id}` | Perbarui data/status enclosure (mengisi `updated_at`/`updated_by` & `audit_logs`) |
| `POST` | `/api/v1/enclosures/{id}/calculate-capacity` | Hitung kapasitas & persentase okupansi multi-unit (`head`/`kg`/`m3`/`m2`/dll.) dengan profil spesies |

### `mod-species` — Katalog Spesies & Profil Produksi Berversi
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/species` | Daftar spesies global + custom tenant (filter `category`) |
| `POST` | `/api/v1/species` | Tambah spesies custom organisasi |
| `POST` | `/api/v1/admin/species` | Tambah spesies katalog global *(khusus Platform Super Admin)* |
| `GET` | `/api/v1/species/{id}/profiles` | Daftar profil produksi berversi (`species_production_profiles`) |
| `POST` | `/api/v1/species/{id}/profiles` | Buat versi baru profil produksi (+ opsional tahapan pertumbuhan `growth_stages`) |
| `GET` | `/api/v1/species/profiles/{profile_id}/growth-stages` | Daftar tahapan pertumbuhan (`growth_stages`) pada profil produksi |
| `POST` | `/api/v1/species/profiles/{profile_id}/growth-stages` | Tambah tahapan pertumbuhan pada profil produksi |
| `GET` | `/api/v1/feeding-guidelines` | Daftar rekomendasi pakan (`feeding_guidelines`) per tahap pertumbuhan / profil |
| `POST` | `/api/v1/feeding-guidelines` | Buat panduan dosis pakan baru pada tahap pertumbuhan |
| `PATCH` | `/api/v1/feeding-guidelines/{id}` | Perbarui panduan dosis pakan (mengisi `updated_at`/`updated_by`, menaikkan `version` & `audit_logs`) |
| `DELETE` | `/api/v1/feeding-guidelines/{id}` | Hapus panduan dosis pakan (mencatat `before_data` di `audit_logs`) |

### `mod-production` — Batch/Cohort, Populasi, Tag Individu & Output
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/batches` | Daftar batch/cohort produksi |
| `GET` | `/api/v1/batches/summary` | Daftar ringkasan batch (enclosure aktif, populasi, ABW, ADG, SGR, estimasi biomassa) |
| `POST` | `/api/v1/batches` | Buat batch baru + assignment enclosure awal (cek gerbang biosecurity/karantina & kapasitas multi-unit + profil spesies) |
| `GET` | `/api/v1/batches/{id}` | Detail batch beserta populasi, pertumbuhan & estimasi biomassa terkini |
| `PATCH` | `/api/v1/batches/{id}` | Perbarui target/status/catatan batch (validasi state machine & menutup `released_at` saat `completed`/`cancelled`) |
| `POST` | `/api/v1/batches/{id}/transfer` | Pindahkan batch ke enclosure lain dalam satu transaksi (cek biosecurity, menutup assignment lama, validasi kapasitas multi-unit, membuka assignment baru, mengisi `audit_logs` & `outbox_events`) |
| `POST` | `/api/v1/batches/{id}/harvest-forecast` | Proyeksi hasil panen daging (`HARVEST_FORECAST`), telur (`EGG_OUTPUT_FORECAST`), dan susu (`MILK_OUTPUT_FORECAST`) beserta jendela kesiapan panen H-14 otomatis dari profil berversi |
| `GET` | `/api/v1/batches/{id}/stock-movements` | Daftar riwayat pergerakan populasi (`stock_movements`) batch |
| `POST` | `/api/v1/batches/{id}/stock-movements` | Catat pergerakan populasi (`additional_stock`, `birth`, `purchase`, `cull`, `adjustment`) hanya pada batch aktif |
| `POST` | `/api/v1/stock-movements/{id}/reverse` | Buat entri koreksi pembalik (*reversal*) untuk `stock_movements` |
| `GET` | `/api/v1/batches/{id}/tags` | Daftar tag individu (`individual_tags`) pada batch beserta silsilah (`sire_tag_id`, `dam_tag_id`) |
| `POST` | `/api/v1/batches/{id}/tags` | Daftarkan tag individu baru (eartag/RFID/ring) & sinkronkan penambahan populasi |
| `PATCH` | `/api/v1/batches/{batch_id}/tags/{tag_id}` | Perbarui status (`active`, `culled`, `deceased`, `sold`, `transferred`), jenis kelamin, target batch, atau catatan tag individu & sinkronkan `stock_movements` |
| `GET` | `/api/v1/batches/{id}/growth-samples` | Daftar riwayat sampling pertumbuhan batch |
| `POST` | `/api/v1/batches/{id}/growth-samples` | Input sampling pertumbuhan (hitung ABW, ADG, SGR) |
| `GET` | `/api/v1/batches/{id}/outputs` | Daftar riwayat output produksi batch |
| `POST` | `/api/v1/batches/{id}/outputs` | Catat output (`meat`, `egg`, `milk`, `fry`, `cull`, `offspring`, `other`) dengan verifikasi masa henti obat (`withdrawal_days`) |

### `mod-feeding` — Pakan, Gudang & Kalkulator FCR
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/warehouses` | Daftar gudang organisasi |
| `POST` | `/api/v1/warehouses` | Buat gudang baru |
| `GET` | `/api/v1/feed-products` | Daftar SKU pakan/ransum |
| `POST` | `/api/v1/feed-products` | Tambah SKU pakan/ransum |
| `GET` | `/api/v1/feed-products/{id}/conversions` | Daftar faktor konversi satuan (`feed_unit_conversions`) untuk SKU pakan |
| `POST` | `/api/v1/feed-products/{id}/conversions` | Tambah faktor konversi satuan SKU pakan (`kg`, `g`, `bag`, `unit`, `liter`) |
| `PATCH` | `/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}` | Perbarui faktor konversi satuan SKU pakan |
| `DELETE` | `/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}` | Hapus faktor konversi satuan SKU pakan |
| `GET` | `/api/v1/inventory/balances` | Saldo stok gudang per produk & `lot_code` (`inventory_balances`) |
| `GET` | `/api/v1/inventory/transactions` | Daftar riwayat transaksi gudang beserta item line-nya |
| `POST` | `/api/v1/inventory/transactions` | Catat transaksi gudang (`receipt`, `issue`, `transfer` + `destination_warehouse_id`, `adjustment` + `direction`, `return`) dengan status `draft` atau `posted` |
| `POST` | `/api/v1/inventory/transactions/{id}/post` | Posting transaksi gudang berstatus `draft` dan mutasikan `inventory_balances` secara atomik |
| `POST` | `/api/v1/inventory/transactions/{id}/void` | Batalkan transaksi gudang berstatus `draft` menjadi `voided` |
| `POST` | `/api/v1/inventory/transactions/{id}/reverse` | Buat transaksi pembalik (*reversal*) untuk transaksi gudang yang sudah `posted` |
| `GET` | `/api/v1/feeding` | Daftar riwayat pemberian pakan organisasi (filter `batch_id`, `warehouse_id`) |
| `POST` | `/api/v1/feeding` | Catat pemberian pakan ke batch aktif (atomik memotong gudang + hitung FCR & varians harian) |
| `GET` | `/api/v1/batches/{id}/fcr` | Hitung Biological FCR & Economic FCR batch (dengan konversi `feed_unit_conversions`, stok tambahan & biomassa mortalitas/cull) |
| `GET` | `/api/v1/batches/{id}/feeding-variance` | Bandingkan realisasi pemberian pakan harian terhadap rekomendasi ransum `feeding_guidelines` |

### `mod-environment` — Kualitas Air & Lingkungan Kandang
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/environment/metrics` | Daftar katalog metrik lingkungan (`water`, `air`, `soil`, `housing`, `feed`) |
| `GET` | `/api/v1/enclosures/{id}/environment` | Histori pembacaan lingkungan pada enclosure |
| `GET` | `/api/v1/batches/{id}/environment` | Histori pembacaan lingkungan yang terkait ke batch |
| `POST` | `/api/v1/environment/readings` | Catat pembacaan manual (+ evaluasi ambang profil spesies otomatis) |
| `POST` | `/api/v1/environment/iot-ingest` | Endpoint ingesti IoT terautentikasi JWT user (memerlukan fitur paket `iot`) |
| `POST` | `/api/v1/iot/ingest` | Endpoint ingesti perangkat sensor IoT V2 terautentikasi header `X-Device-Key` (auto-alert ke outbox) |

### `mod-health` — Vaksin, Pengobatan, Mortalitas & Biosecurity
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/batches/{id}/vaccinations` | Daftar jadwal vaksinasi batch |
| `POST` | `/api/v1/batches/{id}/vaccinations` | Buat jadwal vaksinasi baru |
| `PATCH` | `/api/v1/vaccinations/{id}` | Perbarui status vaksinasi (mengisi `updated_at`/`updated_by` & `audit_logs`) |
| `GET` | `/api/v1/batches/{id}/health-records` | Daftar riwayat observasi penyakit & pengobatan batch |
| `POST` | `/api/v1/batches/{id}/health-records` | Catat observasi penyakit atau pengobatan |
| `GET` | `/api/v1/batches/{id}/mortalities` | Daftar riwayat mortalitas batch |
| `POST` | `/api/v1/batches/{id}/mortalities` | Catat mortalitas (atomik mengurangi `population_balances` & sinkronisasi tag individu `deceased`) |
| `GET` | `/api/v1/farms/{id}/biosecurity-logs` | Daftar riwayat log biosecurity per farm (filter `enclosure_id`, `activity_type`, `passed`) |
| `POST` | `/api/v1/farms/{id}/biosecurity-logs` | Catat log biosecurity (sanitasi, karantina, tamu/kendaraan) |

### `mod-finance` — Biaya, Penjualan, Rekening Kas, HPP & P&L
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/finance/expense-categories` | Katalog kategori biaya sistem & custom organisasi |
| `POST` | `/api/v1/finance/expense-categories` | Buat kategori biaya custom organisasi |
| `GET` | `/api/v1/finance/expenses` | Daftar biaya operasional/langsung (filter `batch_id`, `farm_id`, `category_id`) |
| `POST` | `/api/v1/finance/expenses` | Catat biaya operasional/langsung (+ opsional debit `financial_account_id` ke `financial_ledger_entries`) |
| `GET` | `/api/v1/finance/sales` | Daftar transaksi penjualan beserta item line-nya |
| `POST` | `/api/v1/finance/sales` | Catat transaksi penjualan terkait `production_outputs` (+ opsional kredit `financial_account_id`) |
| `GET` | `/api/v1/finance/accounts` | Daftar rekening kas/bank/e-wallet operasional organisasi |
| `POST` | `/api/v1/finance/accounts` | Buat rekening operasional baru (+ entri ledger `'opening'` opsional) |
| `PATCH` | `/api/v1/finance/accounts/{id}` | Perbarui nama, status aktif, atau catatan rekening |
| `GET` | `/api/v1/finance/accounts/{id}/ledger` | Riwayat ledger append-only rekening (`financial_ledger_entries`) |
| `POST` | `/api/v1/finance/accounts/transfer` | Transfer saldo atomik antar rekening dengan row lock berurutan |
| `GET` | `/api/v1/batches/{id}/financial-summary` | Hitung rincian biaya (bibit/stok, pakan ternormalisasi satuan, kesehatan, operasional + pro-rata overhead farm), pendapatan, HPP per kg hidup & unit output, dan Laba/Rugi |

### `mod-analytics` — Analitik Lintas Unit, Snapshot & Simulasi Kalkulasi
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/analytics/overview` | Ringkasan KPI organisasi (populasi, estimasi biomassa, stok gudang, notifikasi belum dibaca, konflik sync) |
| `GET` | `/api/v1/analytics/feed-stock-projections` | Proyeksi kebutuhan pakan 7 hari & titik *reorder* per gudang/SKU (`FEED_STOCK_PROJECTION`) |
| `GET` | `/api/v1/analytics/comparisons` | Perbandingan performa lintas farm, kandang/kolam, dan antar batch/siklus |
| `GET` | `/api/v1/analytics/calculation-runs` | Daftar riwayat `calculation_runs` berversi |
| `POST` | `/api/v1/analytics/batches/{id}/snapshot` | Hitung dan simpan snapshot `calculation_runs` hari ini untuk satu batch |
| `GET` | `/api/v1/batches/{id}/analytics` | Paket metrik lengkap batch termasuk `ESCALATION_STATUS`, confidence band panen, FCR, HPP, & break-even |
| `POST` | `/api/v1/batches/{id}/break-even-simulation` | Simulasi harga jual impas (`BREAK_EVEN_PRICE`) & skenario target profit margin |
| `POST` | `/api/v1/batches/{id}/ration-plan` | Hitung kebutuhan ransum harian/7 hari (`RATION_REQUIREMENT`) dan cek kecukupan stok gudang |

### `mod-notifications` & `mod-attachments` — Notifikasi & Berkas
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/notifications` | Daftar notifikasi organisasi (`channel`, `severity`, `unread_only`) + `unread_count` |
| `PATCH` | `/api/v1/notifications/{id}/read` | Tandai satu notifikasi telah dibaca |
| `POST` | `/api/v1/notifications/read-all` | Tandai seluruh notifikasi belum dibaca menjadi dibaca |
| `GET` | `/api/v1/notifications/preferences` | Daftar preferensi kanal notifikasi user & default organisasi |
| `PUT` | `/api/v1/notifications/preferences` | Simpan preferensi kanal (`in_app`, `webhook`, `email`, `push`, `whatsapp`) & ambang severitas |
| `GET` | `/api/v1/attachments` | Daftar lampiran foto/dokumen berdasarkan `entity_type` & `entity_id` |
| `POST` | `/api/v1/attachments` | Simpan metadata lampiran eksternal atau unggah biner lokal (Base64 + verifikasi SHA-256) |
| `GET` | `/api/v1/attachments/{id}/content` | Unduh byte biner lokal atau redirect ke URL eksternal |
| `PUT` | `/api/v1/attachments/{id}/content` | Unggah/ganti konten biner lokal dengan verifikasi SHA-256 |
| `DELETE` | `/api/v1/attachments/{id}` | Hapus lampiran dan file lokal terkait |

### `mod-linkage` — Rantai Pasok Hulu & Akses Pasar Hilir
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` / `POST` | `/api/v1/linkage/suppliers` | Daftar & tambah pemasok pakan/vitamin/bibit terkurasi |
| `GET` / `POST` | `/api/v1/linkage/suppliers/{id}/catalog` | Katalog SKU item pemasok beserta MOQ dan harga indikatif |
| `GET` / `POST` | `/api/v1/linkage/group-buying-pools` | Daftar & buat pool pembelian kolektif antar-peternak |
| `GET` / `POST` | `/api/v1/linkage/purchase-orders` | Daftar & buat Purchase Order multi-item ke pemasok |
| `PATCH` | `/api/v1/linkage/purchase-orders/{id}/status` | Ubah status PO (`submitted`, `confirmed`, `cancelled`) |
| `POST` | `/api/v1/linkage/purchase-orders/{id}/receive` | Terima barang PO atomik ke `inventory_transactions`, `expenses`, & `financial_ledger_entries` |
| `GET` / `POST` | `/api/v1/linkage/buyers` | Direktori pembeli / offtaker |
| `GET` / `POST` | `/api/v1/linkage/harvest-listings` | Publikasi estimasi panen batch disertai perbandingan batas bawah HPP (`below_hpp_warning`) |
| `GET` | `/api/v1/batches/{id}/traceability` | Kartu traceability batch (asal bibit, FCR, HPP, pakan, vaksinasi, histori listing/offtake) |
| `GET` / `POST` | `/api/v1/linkage/offtake-offers` | Penawaran offtake terhadap listing panen |
| `PATCH` | `/api/v1/linkage/offtake-offers/{id}/respond` | Terima, tolak, atau batalkan penawaran offtake |
| `POST` | `/api/v1/linkage/offtake-offers/{id}/fulfill` | Eksekusi offtake sekaligus ke `production_outputs`, `stock_movements`, `sales`, & `financial_ledger_entries` |

### `mod-sync` — Offline Sync & Manajemen Perangkat IoT V2
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/sync/devices` | Daftar perangkat terdaftar (mobile/web/IoT) milik organisasi aktif |
| `POST` | `/api/v1/sync/devices` | Registrasi perangkat mobile/web |
| `POST` | `/api/v1/sync/devices/{id}/revoke` | Cabut akses perangkat (mobile/web maupun sensor IoT) |
| `POST` | `/api/v1/iot/devices` | Daftarkan sensor IoT V2 & terbitkan API key mentah satu kali (`api_key_hash` disimpan) |
| `POST` | `/api/v1/iot/devices/{id}/rotate-key` | Rotasi API key perangkat sensor IoT V2 |
| `POST` | `/api/v1/sync/push` | Kirim batch *sync operations* dari mobile SQLite (idempoten, eksekusi mutasi domain di dalam `SAVEPOINT` dengan row lock `FOR UPDATE` & deteksi konflik) |
| `GET` | `/api/v1/sync/pull` | Tarik delta perubahan sejak `cursor` terakhir dari `outbox_events` |
| `GET` | `/api/v1/sync/conflicts` | Daftar konflik yang perlu resolusi manual |
| `POST` | `/api/v1/sync/conflicts/{id}/resolve` | Selesaikan konflik sinkronisasi (`server_wins`, `client_wins` khusus non-ledger, `merged`, atau `manual`) dengan pemeriksaan permission domain |

### System Logs (`api-server`)
| Method | Path | Deskripsi |
| --- | --- | --- |
| `GET` | `/api/v1/system/logs` | Daftar arsip & file log harian sistem (`org.manage`) |
| `POST` | `/api/v1/system/logs/sync` | Sinkronisasi indeks arsip file log ke `system_log_archives` (`org.manage`) |
| `GET` | `/api/v1/system/logs/stream` | Stream log langsung via Server-Sent Events (`org.manage`) |
| `GET` | `/api/v1/system/logs/{file_name}/content` | Baca isi file log harian spesifik (`org.manage`) |
