<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import {
  formatDateTime,
  formatDecimal,
  generateUuid,
  toIsoUtcOrNow,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  FeedUnitConversionDto,
  InventoryBalanceDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const toast = ref<UiToast | null>(null);
const balances = ref<InventoryBalanceDto[]>([]);
const warehouseFilter = ref<string>("ALL");
const selectedFeedId = ref<string>("");
const conversions = ref<FeedUnitConversionDto[]>([]);

const canWriteFeeding = computed(() => auth.hasPermission("feeding.write"));
const canManageFarm = computed(() => auth.hasPermission("farm.manage"));

const feedById = computed(
  () => new Map(operations.feedProducts.value.map((f) => [f.id, f])),
);

const filteredBalances = computed(() => {
  if (warehouseFilter.value === "ALL") return balances.value;
  return balances.value.filter((b) => b.warehouse_id === warehouseFilter.value);
});

const warehouseForm = reactive({
  farm_id: "",
  code: "",
  name: "",
});
const savingWarehouse = ref(false);

const feedForm = reactive({
  sku: "",
  name: "",
  brand: "",
  default_unit: "kg",
  protein_percent: "",
});
const savingFeed = ref(false);

const convForm = reactive({
  from_unit: "",
  to_unit: "kg",
  factor: "",
});
const savingConv = ref(false);

const txForm = reactive({
  warehouse_id: "",
  transaction_type: "receipt" as "receipt" | "issue" | "transfer" | "adjustment" | "return",
  occurred_at: "",
  reference_code: "",
  notes: "",
  lines: [
    {
      feed_product_id: "",
      quantity: "",
      unit: "kg",
      unit_cost: "",
    },
  ],
});
const savingTx = ref(false);

const feedingForm = reactive({
  batch_id: "",
  enclosure_id: "",
  feed_product_id: "",
  warehouse_id: "",
  quantity: "",
  unit: "kg",
  fed_at: "",
  notes: "",
});
const savingFeeding = ref(false);

async function loadPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    balances.value = await operations.services.feeding.listInventoryBalances();

    if (!warehouseForm.farm_id && operations.farms.value[0]) {
      warehouseForm.farm_id = operations.farms.value[0].id;
    }
    if (!selectedFeedId.value && operations.feedProducts.value[0]) {
      selectedFeedId.value = operations.feedProducts.value[0].id;
    }
    if (!txForm.warehouse_id && operations.warehouses.value[0]) {
      txForm.warehouse_id = operations.warehouses.value[0].id;
    }
    if (txForm.lines[0] && !txForm.lines[0].feed_product_id && operations.feedProducts.value[0]) {
      txForm.lines[0].feed_product_id = operations.feedProducts.value[0].id;
    }
    if (!feedingForm.batch_id && operations.activeBatches.value[0]) {
      feedingForm.batch_id = operations.activeBatches.value[0].id;
      feedingForm.enclosure_id =
        operations.activeBatches.value[0].active_enclosure_id ??
        operations.enclosures.value[0]?.id ??
        "";
    }
    if (!feedingForm.enclosure_id && operations.enclosures.value[0]) {
      feedingForm.enclosure_id = operations.enclosures.value[0].id;
    }
    if (!feedingForm.feed_product_id && operations.feedProducts.value[0]) {
      feedingForm.feed_product_id = operations.feedProducts.value[0].id;
    }
    if (!feedingForm.warehouse_id && operations.warehouses.value[0]) {
      feedingForm.warehouse_id = operations.warehouses.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat data gudang & pakan.",
    };
  } finally {
    loading.value = false;
  }
}

watch(
  () => feedingForm.batch_id,
  (batchId) => {
    const b = operations.activeBatches.value.find((item) => item.id === batchId);
    if (b?.active_enclosure_id) {
      feedingForm.enclosure_id = b.active_enclosure_id;
    }
  },
);

async function loadConversions(feedId: string) {
  conversions.value = [];
  if (!feedId || !auth.hasOrganization.value) return;
  try {
    conversions.value = await operations.services.feeding.listConversions(feedId);
  } catch {
    conversions.value = [];
  }
}

watch(selectedFeedId, (id) => {
  void loadConversions(id);
});

async function handleCreateWarehouse() {
  if (!warehouseForm.farm_id || !warehouseForm.code.trim() || !warehouseForm.name.trim()) {
    toast.value = { type: "error", message: "Farm, kode, dan nama gudang wajib diisi." };
    return;
  }
  savingWarehouse.value = true;
  try {
    await operations.services.feeding.createWarehouse({
      farm_id: warehouseForm.farm_id,
      code: warehouseForm.code.trim(),
      name: warehouseForm.name.trim(),
    });
    warehouseForm.code = "";
    warehouseForm.name = "";
    toast.value = { type: "success", message: "Gudang berhasil ditambahkan." };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah gudang.",
    };
  } finally {
    savingWarehouse.value = false;
  }
}

async function handleCreateFeed() {
  if (!feedForm.sku.trim() || !feedForm.name.trim()) {
    toast.value = { type: "error", message: "SKU dan nama produk pakan wajib diisi." };
    return;
  }
  savingFeed.value = true;
  try {
    const created = await operations.services.feeding.createFeedProduct({
      sku: feedForm.sku.trim(),
      name: feedForm.name.trim(),
      brand: feedForm.brand.trim() || null,
      default_unit: feedForm.default_unit || "kg",
      protein_percent: feedForm.protein_percent.trim() || null,
    });
    feedForm.sku = "";
    feedForm.name = "";
    feedForm.brand = "";
    feedForm.protein_percent = "";
    selectedFeedId.value = created.id;
    toast.value = { type: "success", message: "Produk pakan ditambahkan." };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah produk pakan.",
    };
  } finally {
    savingFeed.value = false;
  }
}

async function handleCreateConversion() {
  if (!selectedFeedId.value || !convForm.from_unit.trim() || !convForm.factor.trim()) {
    toast.value = { type: "error", message: "Satuan asal dan faktor konversi wajib diisi." };
    return;
  }
  savingConv.value = true;
  try {
    const feed = feedById.value.get(selectedFeedId.value);
    await operations.services.feeding.createConversion(selectedFeedId.value, {
      from_unit: convForm.from_unit.trim(),
      to_unit: convForm.to_unit.trim() || feed?.default_unit || "kg",
      factor: convForm.factor.trim(),
    });
    convForm.from_unit = "";
    convForm.factor = "";
    await loadConversions(selectedFeedId.value);
    toast.value = { type: "success", message: "Konversi satuan pakan ditambahkan." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah konversi.",
    };
  } finally {
    savingConv.value = false;
  }
}

async function handleDeleteConversion(conv: FeedUnitConversionDto) {
  try {
    await operations.services.feeding.deleteConversion(
      conv.feed_product_id,
      conv.from_unit,
      conv.to_unit,
    );
    await loadConversions(selectedFeedId.value);
    toast.value = { type: "success", message: "Konversi satuan dihapus." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghapus konversi.",
    };
  }
}

function addTxLine() {
  txForm.lines.push({
    feed_product_id: operations.feedProducts.value[0]?.id ?? "",
    quantity: "",
    unit: "kg",
    unit_cost: "",
  });
}

function removeTxLine(index: number) {
  if (txForm.lines.length > 1) {
    txForm.lines.splice(index, 1);
  }
}

async function handleSubmitInventoryTx() {
  if (!txForm.warehouse_id) {
    toast.value = { type: "error", message: "Pilih gudang terlebih dahulu." };
    return;
  }
  const validLines = txForm.lines
    .filter((l) => l.feed_product_id && l.quantity.trim())
    .map((l) => ({
      feed_product_id: l.feed_product_id,
      quantity: l.quantity.trim(),
      unit: l.unit || "kg",
      unit_cost: l.unit_cost.trim() || null,
    }));
  if (validLines.length === 0) {
    toast.value = { type: "error", message: "Minimal 1 baris produk & kuantitas harus diisi." };
    return;
  }
  savingTx.value = true;
  try {
    await operations.services.feeding.createInventoryTransaction({
      warehouse_id: txForm.warehouse_id,
      transaction_type: txForm.transaction_type,
      occurred_at: toIsoUtcOrNow(txForm.occurred_at),
      reference_code: txForm.reference_code.trim() || null,
      notes: txForm.notes.trim() || null,
      idempotency_key: generateUuid(),
      lines: validLines,
    });
    txForm.reference_code = "";
    txForm.notes = "";
    txForm.lines = [
      {
        feed_product_id: operations.feedProducts.value[0]?.id ?? "",
        quantity: "",
        unit: "kg",
        unit_cost: "",
      },
    ];
    toast.value = { type: "success", message: "Transaksi stok gudang tercatat." };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat transaksi stok.",
    };
  } finally {
    savingTx.value = false;
  }
}

async function handleRecordFeeding() {
  if (
    !feedingForm.batch_id ||
    !feedingForm.enclosure_id ||
    !feedingForm.feed_product_id ||
    !feedingForm.warehouse_id ||
    !feedingForm.quantity.trim()
  ) {
    toast.value = {
      type: "error",
      message: "Batch, kandang, produk pakan, gudang, dan kuantitas wajib diisi.",
    };
    return;
  }
  savingFeeding.value = true;
  try {
    await operations.services.feeding.recordFeeding({
      batch_id: feedingForm.batch_id,
      enclosure_id: feedingForm.enclosure_id,
      feed_product_id: feedingForm.feed_product_id,
      warehouse_id: feedingForm.warehouse_id,
      quantity: feedingForm.quantity.trim(),
      unit: feedingForm.unit || "kg",
      fed_at: toIsoUtcOrNow(feedingForm.fed_at),
      notes: feedingForm.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    feedingForm.quantity = "";
    feedingForm.notes = "";
    toast.value = { type: "success", message: "Pemberian pakan dicatat & stok gudang otomatis dipotong." };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat pemberian pakan.",
    };
  } finally {
    savingFeeding.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadPage();
});

onMounted(() => {
  const nowSlice = new Date().toISOString().slice(0, 16);
  if (!txForm.occurred_at) txForm.occurred_at = nowSlice;
  if (!feedingForm.fed_at) feedingForm.fed_at = nowSlice;
  if (auth.hasOrganization.value) void loadPage();
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) void loadPage();
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Gudang, Stok &amp; Pemberian Pakan
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Kelola saldo stok append-only, konversi sak ke kg, dan catat pemberian pakan harian batch.
        </p>
      </div>
      <button
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
        @click="loadPage"
      >
        {{ loading ? "Memuat..." : "Muat Ulang" }}
      </button>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengelola Gudang &amp; Pakan" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <!-- Live Inventory Balances -->
      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-6 py-4">
          <h2 class="text-sm font-semibold text-white">
            Saldo Stok Gudang Real-time ({{ filteredBalances.length }})
          </h2>
          <select
            v-model="warehouseFilter"
            aria-label="Filter Gudang"
            class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-slate-200"
          >
            <option value="ALL">Semua Gudang</option>
            <option v-for="w in operations.warehouses.value" :key="w.id" :value="w.id">
              {{ w.name }} ({{ w.code }})
            </option>
          </select>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-5 py-3">Gudang</th>
                <th class="px-5 py-3">Produk Pakan</th>
                <th class="px-5 py-3">Lot</th>
                <th class="px-5 py-3">Saldo Tersedia</th>
                <th class="px-5 py-3">Terakhir Diperbarui</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="filteredBalances.length === 0">
                <td colspan="5" class="px-5 py-6 text-center text-slate-500">
                  Belum ada saldo stok. Catat penerimaan (receipt) terlebih dahulu.
                </td>
              </tr>
              <tr v-for="b in filteredBalances" :key="`${b.warehouse_id}-${b.feed_product_id}-${b.lot_code}`">
                <td class="px-5 py-3 font-medium text-white">
                  {{ b.warehouse_name }} ({{ b.warehouse_code }})
                </td>
                <td class="px-5 py-3">
                  {{ b.product_name }} ({{ b.product_sku }})
                </td>
                <td class="px-5 py-3 font-mono text-slate-400">{{ b.lot_code || "—" }}</td>
                <td class="px-5 py-3 font-semibold text-emerald-300 tabular-nums">
                  {{ formatDecimal(b.quantity, 3) }} {{ b.default_unit }}
                </td>
                <td class="px-5 py-3 text-slate-400">{{ formatDateTime(b.updated_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Operational Forms: Feeding + Multi-line Inventory Tx -->
      <div v-if="canWriteFeeding" class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Daily Feeding Form -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
          <h2 class="text-sm font-semibold text-white">Catat Pemberian Pakan Harian</h2>
          <p class="mt-0.5 text-xs text-slate-400">
            Mengurangi stok gudang secara atomik dan memicu perhitungan ulang FCR.
          </p>
          <form class="mt-4 space-y-3" @submit.prevent="handleRecordFeeding">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Batch Aktif *</label>
                <select
                  v-model="feedingForm.batch_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option value="" disabled>Pilih batch...</option>
                  <option v-for="b in operations.activeBatches.value" :key="b.id" :value="b.id">
                    {{ b.batch_code }} ({{ b.current_population }} ekor)
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kandang / Kolam *</label>
                <select
                  v-model="feedingForm.enclosure_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option value="" disabled>Pilih kandang...</option>
                  <option v-for="e in operations.enclosures.value" :key="e.id" :value="e.id">
                    {{ e.name }} ({{ e.code }})
                  </option>
                </select>
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Gudang Sumber *</label>
                <select
                  v-model="feedingForm.warehouse_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option v-for="w in operations.warehouses.value" :key="w.id" :value="w.id">
                    {{ w.name }}
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Produk Pakan *</label>
                <select
                  v-model="feedingForm.feed_product_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option v-for="f in operations.feedProducts.value" :key="f.id" :value="f.id">
                    {{ f.name }}
                  </option>
                </select>
              </div>
            </div>
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Jumlah *</label>
                <input
                  v-model="feedingForm.quantity"
                  type="text"
                  inputmode="decimal"
                  required
                  placeholder="25.5"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Satuan</label>
                <input
                  v-model="feedingForm.unit"
                  type="text"
                  placeholder="kg / sak"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Waktu</label>
                <input
                  v-model="feedingForm.fed_at"
                  type="datetime-local"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Catatan</label>
              <input
                v-model="feedingForm.notes"
                type="text"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="savingFeeding"
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingFeeding ? "Memproses..." : "Catat Pemberian Pakan" }}
            </button>
          </form>
        </section>

        <!-- Multi-line Inventory Transaction -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
          <h2 class="text-sm font-semibold text-white">Transaksi Ledger Stok Gudang</h2>
          <form class="mt-4 space-y-3" @submit.prevent="handleSubmitInventoryTx">
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Gudang *</label>
                <select
                  v-model="txForm.warehouse_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option v-for="w in operations.warehouses.value" :key="w.id" :value="w.id">
                    {{ w.name }}
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Jenis</label>
                <select
                  v-model="txForm.transaction_type"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option value="receipt">Penerimaan (receipt)</option>
                  <option value="issue">Pengeluaran (issue)</option>
                  <option value="adjustment">Penyesuaian</option>
                  <option value="return">Retur (return)</option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Referensi</label>
                <input
                  v-model="txForm.reference_code"
                  type="text"
                  placeholder="PO-001"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>

            <div class="space-y-2">
              <div class="flex items-center justify-between text-xs text-slate-400">
                <span>Item Transaksi</span>
                <button
                  type="button"
                  class="text-emerald-400 hover:text-emerald-300"
                  @click="addTxLine"
                >
                  + Tambah Baris
                </button>
              </div>
              <div
                v-for="(line, idx) in txForm.lines"
                :key="idx"
                class="grid grid-cols-12 gap-2"
              >
                <select
                  v-model="line.feed_product_id"
                  class="col-span-5 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                >
                  <option v-for="f in operations.feedProducts.value" :key="f.id" :value="f.id">
                    {{ f.name }}
                  </option>
                </select>
                <input
                  v-model="line.quantity"
                  type="text"
                  inputmode="decimal"
                  placeholder="Qty"
                  class="col-span-3 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
                <input
                  v-model="line.unit"
                  type="text"
                  placeholder="kg"
                  class="col-span-2 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
                <button
                  type="button"
                  class="col-span-2 rounded-lg border border-slate-700 bg-slate-800 px-2 py-1.5 text-[11px] text-slate-300 hover:bg-slate-700"
                  @click="removeTxLine(idx)"
                >
                  Hapus
                </button>
              </div>
            </div>

            <button
              type="submit"
              :disabled="savingTx"
              class="w-full rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-xs font-semibold text-white hover:bg-slate-700 disabled:opacity-50"
            >
              {{ savingTx ? "Menyimpan..." : "Simpan Transaksi Stok" }}
            </button>
          </form>
        </section>
      </div>

      <!-- Setup Catalogs: Warehouses, Feed Products & Unit Conversions -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Warehouses -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h3 class="text-sm font-semibold text-white">
            Gudang ({{ operations.warehouses.value.length }})
          </h3>
          <ul class="space-y-1.5 text-xs text-slate-300">
            <li
              v-for="w in operations.warehouses.value"
              :key="w.id"
              class="flex justify-between rounded border border-slate-800 bg-slate-950/60 px-3 py-2"
            >
              <span>{{ w.name }}</span>
              <span class="font-mono text-slate-400">{{ w.code }}</span>
            </li>
          </ul>
          <form
            v-if="canManageFarm"
            class="border-t border-slate-800 pt-3 space-y-2"
            @submit.prevent="handleCreateWarehouse"
          >
            <select
              v-model="warehouseForm.farm_id"
              required
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            >
              <option v-for="f in operations.farms.value" :key="f.id" :value="f.id">
                {{ f.name }}
              </option>
            </select>
            <div class="grid grid-cols-2 gap-2">
              <input
                v-model="warehouseForm.code"
                type="text"
                required
                placeholder="Kode (GDG-1)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="warehouseForm.name"
                type="text"
                required
                placeholder="Nama Gudang"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="savingWarehouse"
              class="w-full rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Tambah Gudang
            </button>
          </form>
        </section>

        <!-- Feed Products -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h3 class="text-sm font-semibold text-white">
            Produk Pakan ({{ operations.feedProducts.value.length }})
          </h3>
          <ul class="space-y-1.5 max-h-48 overflow-y-auto text-xs">
            <li
              v-for="f in operations.feedProducts.value"
              :key="f.id"
              class="flex cursor-pointer justify-between rounded border px-3 py-2"
              :class="
                selectedFeedId === f.id
                  ? 'border-emerald-600 bg-emerald-950/20 text-white'
                  : 'border-slate-800 bg-slate-950/60 text-slate-300'
              "
              @click="selectedFeedId = f.id"
            >
              <span>{{ f.name }} ({{ f.default_unit }})</span>
              <span class="font-mono text-slate-400">{{ f.sku }}</span>
            </li>
          </ul>
          <form
            v-if="canWriteFeeding"
            class="border-t border-slate-800 pt-3 space-y-2"
            @submit.prevent="handleCreateFeed"
          >
            <div class="grid grid-cols-2 gap-2">
              <input
                v-model="feedForm.sku"
                type="text"
                required
                placeholder="SKU (PELET-781)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="feedForm.name"
                type="text"
                required
                placeholder="Nama Pakan"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <input
                v-model="feedForm.default_unit"
                type="text"
                placeholder="Satuan dasar (kg)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="feedForm.protein_percent"
                type="text"
                placeholder="Protein %"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="savingFeed"
              class="w-full rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Tambah Pakan
            </button>
          </form>
        </section>

        <!-- Unit Conversions -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h3 class="text-sm font-semibold text-white">
            Konversi Satuan ({{ feedById.get(selectedFeedId)?.name ?? "Pilih pakan" }})
          </h3>
          <ul class="space-y-1.5 text-xs">
            <li
              v-for="c in conversions"
              :key="`${c.feed_product_id}-${c.from_unit}-${c.to_unit}`"
              class="flex items-center justify-between rounded border border-slate-800 bg-slate-950/60 px-3 py-2 text-slate-200"
            >
              <span>1 {{ c.from_unit }} = {{ formatDecimal(c.factor, 3) }} {{ c.to_unit }}</span>
              <button
                v-if="canWriteFeeding"
                type="button"
                class="text-[11px] text-rose-300 hover:text-rose-200"
                @click="handleDeleteConversion(c)"
              >
                Hapus
              </button>
            </li>
            <li v-if="conversions.length === 0" class="text-xs text-slate-500">
              Belum ada konversi satuan untuk pakan ini.
            </li>
          </ul>
          <form
            v-if="canWriteFeeding && selectedFeedId"
            class="border-t border-slate-800 pt-3 grid grid-cols-3 gap-2"
            @submit.prevent="handleCreateConversion"
          >
            <input
              v-model="convForm.from_unit"
              type="text"
              required
              placeholder="Dari (sak)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model="convForm.to_unit"
              type="text"
              required
              placeholder="Ke (kg)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model="convForm.factor"
              type="text"
              inputmode="decimal"
              required
              placeholder="Faktor (30)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <button
              type="submit"
              :disabled="savingConv"
              class="col-span-3 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-700"
            >
              Simpan Konversi
            </button>
          </form>
        </section>
      </div>
    </template>
  </div>
</template>
