<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import {
  formatCurrency,
  formatDate,
  formatDecimal,
  formatInteger,
  generateUuid,
  todayDateInput,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  BatchTraceabilityCardDto,
  BuyerDto,
  FinancialAccountDto,
  GroupBuyingPoolDto,
  HarvestListingDto,
  OfftakeOfferDto,
  PurchaseOrderDto,
  SupplierCatalogItemDto,
  SupplierDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const activeTab = ref<"procurement" | "market" | "partners">("procurement");
const loading = ref(false);
const toast = ref<UiToast | null>(null);

const canWriteFinance = computed(() => auth.hasPermission("finance.write"));
const currency = computed(
  () => auth.activeOrganization.value?.default_currency ?? "IDR",
);

const suppliers = ref<SupplierDto[]>([]);
const selectedSupplierId = ref("");
const catalogItems = ref<SupplierCatalogItemDto[]>([]);
const pools = ref<GroupBuyingPoolDto[]>([]);
const purchaseOrders = ref<PurchaseOrderDto[]>([]);
const buyers = ref<BuyerDto[]>([]);
const listings = ref<HarvestListingDto[]>([]);
const offers = ref<OfftakeOfferDto[]>([]);
const accounts = ref<FinancialAccountDto[]>([]);
const traceability = ref<BatchTraceabilityCardDto | null>(null);
const traceBatchId = ref("");

const supplierForm = reactive({
  code: "",
  name: "",
  category: "feed",
  contact_name: "",
  phone: "",
  service_area: "",
});

const catalogForm = reactive({
  sku: "",
  name: "",
  input_category: "feed",
  feed_product_id: "",
  unit: "kg",
  moq: "1",
  indicative_price: "",
});

const poolForm = reactive({
  code: "",
  title: "",
  supplier_id: "",
  region: "",
  target_delivery_date: "",
});

const poForm = reactive({
  po_number: "",
  supplier_id: "",
  warehouse_id: "",
  group_buying_pool_id: "",
  financial_account_id: "",
  order_date: "",
  feed_product_id: "",
  description: "",
  quantity: "100",
  unit: "kg",
  unit_price: "",
  lot_code: "",
});

const receiveForm = reactive({
  po_id: "",
  financial_account_id: "",
  batch_id: "",
  record_expense: true,
});

const buyerForm = reactive({
  code: "",
  name: "",
  buyer_type: "collector",
  phone: "",
  region: "",
  payment_terms: "",
});

const listingForm = reactive({
  batch_id: "",
  estimated_quantity_kg: "",
  min_offer_price_per_kg: "",
  harvest_window_start: "",
  harvest_window_end: "",
  size_grade: "",
  location_label: "",
});

const offerForm = reactive({
  harvest_listing_id: "",
  buyer_id: "",
  requested_quantity_kg: "",
  offered_price_per_kg: "",
  pickup_date: "",
});

const fulfillForm = reactive({
  offer_id: "",
  actual_quantity_kg: "",
  headcount_removed: "",
  unit_price_per_kg: "",
  financial_account_id: "",
});

const supplierNameById = computed(
  () => new Map(suppliers.value.map((s) => [s.id, s.name])),
);
const buyerNameById = computed(
  () => new Map(buyers.value.map((b) => [b.id, b.name])),
);
const batchCodeById = computed(
  () => new Map(operations.batchSummaries.value.map((b) => [b.id, b.batch_code])),
);

async function loadLinkage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    const [supRes, poolRes, poRes, buyerRes, listRes, offerRes, accRes] =
      await Promise.allSettled([
        operations.services.linkage.listSuppliers({ limit: 100 }),
        operations.services.linkage.listGroupBuyingPools(),
        operations.services.linkage.listPurchaseOrders({ limit: 100 }),
        operations.services.linkage.listBuyers(),
        operations.services.linkage.listHarvestListings({ limit: 100 }),
        operations.services.linkage.listOfftakeOffers({ limit: 100 }),
        operations.services.finance.listAccounts(),
      ]);

    if (supRes.status === "fulfilled") suppliers.value = supRes.value;
    if (poolRes.status === "fulfilled") pools.value = poolRes.value;
    if (poRes.status === "fulfilled") purchaseOrders.value = poRes.value;
    if (buyerRes.status === "fulfilled") buyers.value = buyerRes.value;
    if (listRes.status === "fulfilled") listings.value = listRes.value;
    if (offerRes.status === "fulfilled") offers.value = offerRes.value;
    if (accRes.status === "fulfilled") accounts.value = accRes.value;

    if (!selectedSupplierId.value && suppliers.value[0]) {
      selectedSupplierId.value = suppliers.value[0].id;
    }
    if (!poForm.supplier_id && suppliers.value[0]) {
      poForm.supplier_id = suppliers.value[0].id;
    }
    if (!poForm.warehouse_id && operations.warehouses.value[0]) {
      poForm.warehouse_id = operations.warehouses.value[0].id;
    }
    if (!listingForm.batch_id && operations.batchSummaries.value[0]) {
      listingForm.batch_id = operations.batchSummaries.value[0].id;
      traceBatchId.value = operations.batchSummaries.value[0].id;
    }
    if (!offerForm.buyer_id && buyers.value[0]) {
      offerForm.buyer_id = buyers.value[0].id;
    }
    if (!offerForm.harvest_listing_id && listings.value[0]) {
      offerForm.harvest_listing_id = listings.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat rantai pasok.",
    };
  } finally {
    loading.value = false;
  }
}

watch(selectedSupplierId, async (supId) => {
  catalogItems.value = [];
  if (!supId || !auth.hasOrganization.value) return;
  try {
    catalogItems.value =
      await operations.services.linkage.listSupplierCatalog(supId);
  } catch {
    catalogItems.value = [];
  }
});

async function handleCreateSupplier() {
  try {
    await operations.services.linkage.createSupplier({
      code: supplierForm.code.trim(),
      name: supplierForm.name.trim(),
      category: supplierForm.category,
      contact_name: supplierForm.contact_name.trim() || null,
      phone: supplierForm.phone.trim() || null,
      service_area: supplierForm.service_area.trim() || null,
    });
    supplierForm.code = "";
    supplierForm.name = "";
    toast.value = { type: "success", message: "Pemasok baru ditambahkan." };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah pemasok.",
    };
  }
}

async function handleCreateCatalogItem() {
  if (!selectedSupplierId.value) return;
  try {
    await operations.services.linkage.createSupplierCatalogItem(
      selectedSupplierId.value,
      {
        sku: catalogForm.sku.trim(),
        name: catalogForm.name.trim(),
        input_category: catalogForm.input_category,
        feed_product_id: catalogForm.feed_product_id || null,
        unit: catalogForm.unit,
        moq: catalogForm.moq.trim() || "1",
        indicative_price: catalogForm.indicative_price.trim() || "0",
      },
    );
    catalogForm.sku = "";
    catalogForm.name = "";
    catalogForm.indicative_price = "";
    toast.value = { type: "success", message: "Item katalog ditambahkan." };
    catalogItems.value = await operations.services.linkage.listSupplierCatalog(
      selectedSupplierId.value,
    );
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah katalog.",
    };
  }
}

async function handleCreatePool() {
  try {
    await operations.services.linkage.createGroupBuyingPool({
      code: poolForm.code.trim(),
      title: poolForm.title.trim(),
      supplier_id: poolForm.supplier_id || null,
      region: poolForm.region.trim() || null,
      target_delivery_date: poolForm.target_delivery_date || null,
    });
    poolForm.code = "";
    poolForm.title = "";
    toast.value = { type: "success", message: "Pool pembelian kolektif dibuat." };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat pool.",
    };
  }
}

async function handleCreatePo() {
  try {
    await operations.services.linkage.createPurchaseOrder({
      po_number: poForm.po_number.trim(),
      supplier_id: poForm.supplier_id,
      warehouse_id: poForm.warehouse_id,
      group_buying_pool_id: poForm.group_buying_pool_id || null,
      financial_account_id: poForm.financial_account_id || null,
      order_date: poForm.order_date || todayDateInput(),
      idempotency_key: generateUuid(),
      items: [
        {
          feed_product_id: poForm.feed_product_id || null,
          description: poForm.description.trim(),
          quantity: poForm.quantity.trim(),
          unit: poForm.unit,
          unit_price: poForm.unit_price.trim(),
          lot_code: poForm.lot_code.trim() || null,
        },
      ],
    });
    poForm.po_number = "";
    poForm.description = "";
    poForm.unit_price = "";
    toast.value = { type: "success", message: "Purchase Order berhasil dibuat." };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat PO.",
    };
  }
}

async function handlePoStatus(poId: string, status: string) {
  try {
    await operations.services.linkage.updatePurchaseOrderStatus(poId, { status });
    toast.value = { type: "success", message: `Status PO diubah ke ${status}.` };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mengubah status PO.",
    };
  }
}

async function handleReceivePo(poId: string) {
  try {
    const res = await operations.services.linkage.receivePurchaseOrder(poId, {
      batch_id: receiveForm.batch_id || null,
      financial_account_id: receiveForm.financial_account_id || null,
      record_expense: receiveForm.record_expense,
      idempotency_key: generateUuid(),
    });
    receiveForm.po_id = "";
    toast.value = {
      type: "success",
      message: `PO ${res.purchase_order.po_number} diterima ke gudang & tercatat di keuangan.`,
    };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menerima PO.",
    };
  }
}

async function handleCreateBuyer() {
  try {
    await operations.services.linkage.createBuyer({
      code: buyerForm.code.trim(),
      name: buyerForm.name.trim(),
      buyer_type: buyerForm.buyer_type,
      phone: buyerForm.phone.trim() || null,
      region: buyerForm.region.trim() || null,
      payment_terms: buyerForm.payment_terms.trim() || null,
    });
    buyerForm.code = "";
    buyerForm.name = "";
    toast.value = { type: "success", message: "Pembeli / offtaker ditambahkan." };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah pembeli.",
    };
  }
}

async function handleCreateListing() {
  try {
    const res = await operations.services.linkage.createHarvestListing({
      batch_id: listingForm.batch_id,
      estimated_quantity_kg: listingForm.estimated_quantity_kg.trim(),
      min_offer_price_per_kg: listingForm.min_offer_price_per_kg.trim(),
      harvest_window_start: listingForm.harvest_window_start || todayDateInput(),
      harvest_window_end: listingForm.harvest_window_end || todayDateInput(),
      size_grade: listingForm.size_grade.trim() || null,
      location_label: listingForm.location_label.trim() || null,
    });
    listingForm.estimated_quantity_kg = "";
    listingForm.min_offer_price_per_kg = "";
    toast.value = {
      type: res.below_hpp_warning ? "error" : "success",
      message: res.below_hpp_warning
        ? "Listing dipublikasikan, namun harga minimum di bawah HPP referensi batch!"
        : "Listing rencana panen berhasil dipublikasikan.",
    };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mempublikasikan listing panen.",
    };
  }
}

async function handleCreateOffer() {
  try {
    await operations.services.linkage.createOfftakeOffer({
      harvest_listing_id: offerForm.harvest_listing_id,
      buyer_id: offerForm.buyer_id,
      requested_quantity_kg: offerForm.requested_quantity_kg.trim(),
      offered_price_per_kg: offerForm.offered_price_per_kg.trim(),
      pickup_date: offerForm.pickup_date || null,
      idempotency_key: generateUuid(),
    });
    offerForm.requested_quantity_kg = "";
    offerForm.offered_price_per_kg = "";
    toast.value = { type: "success", message: "Penawaran offtake tercatat." };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat penawaran.",
    };
  }
}

async function handleRespondOffer(offerId: string, decision: "accept" | "reject" | "cancel") {
  try {
    await operations.services.linkage.respondOfftakeOffer(offerId, { decision });
    toast.value = { type: "success", message: `Penawaran ${decision}.` };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal merespons penawaran.",
    };
  }
}

async function handleFulfillOffer(offerId: string) {
  try {
    const res = await operations.services.linkage.fulfillOfftakeOffer(offerId, {
      actual_quantity_kg: fulfillForm.actual_quantity_kg.trim() || null,
      headcount_removed: fulfillForm.headcount_removed.trim()
        ? Number.parseInt(fulfillForm.headcount_removed, 10)
        : null,
      unit_price_per_kg: fulfillForm.unit_price_per_kg.trim() || null,
      financial_account_id: fulfillForm.financial_account_id || null,
      idempotency_key: generateUuid(),
    });
    fulfillForm.offer_id = "";
    toast.value = {
      type: "success",
      message: `Offtake selesai! Penjualan senilai ${formatCurrency(res.total_sale_amount, currency.value)} tercatat.`,
    };
    await loadLinkage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menyelesaikan offtake.",
    };
  }
}

async function handleLoadTraceability() {
  if (!traceBatchId.value) return;
  try {
    traceability.value = await operations.services.linkage.getBatchTraceability(
      traceBatchId.value,
    );
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat kartu traceability.",
    };
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadLinkage();
});

onMounted(() => {
  const today = todayDateInput();
  if (!poForm.order_date) poForm.order_date = today;
  if (!listingForm.harvest_window_start) listingForm.harvest_window_start = today;
  if (!listingForm.harvest_window_end) listingForm.harvest_window_end = today;
  if (auth.hasOrganization.value) void loadLinkage();
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) void loadLinkage();
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Rantai Pasok Hulu &amp; Akses Pasar Panen
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Katalog pemasok, pembelian kolektif, Purchase Order ke gudang, listing panen dengan HPP floor, offtake &amp; traceability.
        </p>
      </div>
      <button
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
        @click="loadLinkage"
      >
        {{ loading ? "Memuat..." : "Muat Ulang" }}
      </button>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengakses Rantai Pasok" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <div class="flex flex-wrap gap-2 border-b border-slate-800 pb-3">
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold"
          :class="activeTab === 'procurement' ? 'bg-emerald-600 text-white' : 'bg-slate-900 text-slate-300 hover:bg-slate-800'"
          @click="activeTab = 'procurement'"
        >
          Pengadaan Hulu &amp; PO ({{ purchaseOrders.length }})
        </button>
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold"
          :class="activeTab === 'market' ? 'bg-emerald-600 text-white' : 'bg-slate-900 text-slate-300 hover:bg-slate-800'"
          @click="activeTab = 'market'"
        >
          Listing Panen, Offtake &amp; Traceability ({{ listings.length }})
        </button>
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold"
          :class="activeTab === 'partners' ? 'bg-emerald-600 text-white' : 'bg-slate-900 text-slate-300 hover:bg-slate-800'"
          @click="activeTab = 'partners'"
        >
          Mitra Pemasok &amp; Pembeli ({{ suppliers.length + buyers.length }})
        </button>
      </div>

      <!-- TAB 1: PROCUREMENT & PO -->
      <div v-if="activeTab === 'procurement'" class="space-y-6">
        <form
          v-if="canWriteFinance"
          class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4"
          @submit.prevent="handleCreatePo"
        >
          <h2 class="text-sm font-semibold text-white">Buat Purchase Order (PO)</h2>
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <input
              v-model="poForm.po_number"
              type="text"
              required
              placeholder="No PO (mis. PO-2026-01)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <select
              v-model="poForm.supplier_id"
              required
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="" disabled>Pilih pemasok...</option>
              <option v-for="s in suppliers" :key="s.id" :value="s.id">{{ s.name }}</option>
            </select>
            <select
              v-model="poForm.warehouse_id"
              required
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="" disabled>Gudang tujuan...</option>
              <option v-for="w in operations.warehouses.value" :key="w.id" :value="w.id">
                {{ w.name }}
              </option>
            </select>
            <select
              v-model="poForm.financial_account_id"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="">Rekening (opsional)</option>
              <option v-for="a in accounts" :key="a.id" :value="a.id">
                {{ a.code }} · {{ a.name }}
              </option>
            </select>
            <select
              v-model="poForm.feed_product_id"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="">SKU Pakan (opsional)</option>
              <option v-for="fp in operations.feedProducts.value" :key="fp.id" :value="fp.id">
                {{ fp.sku }} - {{ fp.name }}
              </option>
            </select>
            <input
              v-model="poForm.description"
              type="text"
              required
              placeholder="Deskripsi item"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <div class="flex gap-2">
              <input
                v-model="poForm.quantity"
                type="text"
                required
                placeholder="Qty"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <select
                v-model="poForm.unit"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
              >
                <option value="kg">kg</option>
                <option value="bag">bag</option>
                <option value="unit">unit</option>
                <option value="liter">liter</option>
              </select>
            </div>
            <input
              v-model="poForm.unit_price"
              type="text"
              required
              placeholder="Harga satuan"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div class="flex justify-end">
            <button
              type="submit"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Ajukan Purchase Order
            </button>
          </div>
        </form>

        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h2 class="text-sm font-semibold text-white">Daftar Purchase Order</h2>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2">No PO</th>
                  <th class="px-4 py-2">Pemasok</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2 text-right">Total</th>
                  <th class="px-4 py-2 text-right">Aksi</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="purchaseOrders.length === 0">
                  <td colspan="5" class="px-4 py-5 text-center text-slate-500">
                    Belum ada Purchase Order.
                  </td>
                </tr>
                <tr v-for="po in purchaseOrders" :key="po.id">
                  <td class="px-4 py-2.5">
                    <div class="font-semibold text-white">{{ po.po_number }}</div>
                    <div class="text-[11px] text-slate-400">{{ formatDate(po.order_date) }}</div>
                  </td>
                  <td class="px-4 py-2.5">{{ supplierNameById.get(po.supplier_id) ?? po.supplier_id }}</td>
                  <td class="px-4 py-2.5 uppercase text-emerald-300">{{ po.status }}</td>
                  <td class="px-4 py-2.5 text-right font-semibold tabular-nums">
                    {{ formatCurrency(po.total_amount, po.currency) }}
                  </td>
                  <td class="px-4 py-2.5 text-right space-x-2 whitespace-nowrap">
                    <button
                      v-if="canWriteFinance && po.status === 'submitted'"
                      type="button"
                      class="rounded border border-sky-700/60 px-2.5 py-1 text-[11px] text-sky-300 hover:bg-sky-950"
                      @click="handlePoStatus(po.id, 'confirmed')"
                    >
                      Konfirmasi
                    </button>
                    <button
                      v-if="canWriteFinance && ['draft', 'submitted', 'confirmed'].includes(po.status)"
                      type="button"
                      class="rounded bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500"
                      @click="receiveForm.po_id = po.id"
                    >
                      Terima ke Gudang
                    </button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <form
            v-if="receiveForm.po_id"
            class="border-t border-slate-800 bg-slate-950/70 p-4 flex flex-wrap items-end gap-3"
            @submit.prevent="handleReceivePo(receiveForm.po_id)"
          >
            <div class="text-xs font-semibold text-emerald-300 w-full">
              Penerimaan Barang PO ke Gudang &amp; Pencatatan Biaya
            </div>
            <select
              v-model="receiveForm.batch_id"
              class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
            >
              <option value="">Biaya tingkat Farm/Umum</option>
              <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                Alokasi Batch {{ b.batch_code }}
              </option>
            </select>
            <select
              v-model="receiveForm.financial_account_id"
              class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
            >
              <option value="">Tanpa Debit Rekening</option>
              <option v-for="a in accounts" :key="a.id" :value="a.id">
                {{ a.code }} · {{ a.name }}
              </option>
            </select>
            <label class="inline-flex items-center gap-1.5 text-xs text-slate-300">
              <input v-model="receiveForm.record_expense" type="checkbox" />
              Catat Expense
            </label>
            <button
              type="submit"
              class="rounded bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white"
            >
              Konfirmasi Terima PO
            </button>
            <button
              type="button"
              class="rounded border border-slate-700 px-3 py-1.5 text-xs text-slate-300"
              @click="receiveForm.po_id = ''"
            >
              Batal
            </button>
          </form>
        </section>

        <!-- Group Buying Pools -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h2 class="text-sm font-semibold text-white">Pool Pembelian Kolektif ({{ pools.length }})</h2>
          <form
            v-if="canWriteFinance"
            class="grid grid-cols-1 gap-3 sm:grid-cols-5"
            @submit.prevent="handleCreatePool"
          >
            <input
              v-model="poolForm.code"
              type="text"
              required
              placeholder="Kode Pool"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <input
              v-model="poolForm.title"
              type="text"
              required
              placeholder="Nama Pool Kolektif"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <input
              v-model="poolForm.region"
              type="text"
              placeholder="Wilayah"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <input
              v-model="poolForm.target_delivery_date"
              type="date"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
            <button
              type="submit"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Buat Pool
            </button>
          </form>
          <div class="grid gap-3 sm:grid-cols-3 text-xs">
            <div v-for="p in pools" :key="p.id" class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="font-semibold text-white">{{ p.title }} ({{ p.code }})</div>
              <div class="text-slate-400 mt-1">Wilayah: {{ p.region ?? "—" }} · Status: {{ p.status }}</div>
            </div>
          </div>
        </section>
      </div>

      <!-- TAB 2: MARKET LINKAGE & TRACEABILITY -->
      <div v-else-if="activeTab === 'market'" class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <form
            v-if="canWriteFinance"
            class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3"
            @submit.prevent="handleCreateListing"
          >
            <h2 class="text-sm font-semibold text-white">Publikasi Listing Panen</h2>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <select
                v-model="listingForm.batch_id"
                required
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih Batch...</option>
                <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                  {{ b.batch_code }}
                </option>
              </select>
              <input
                v-model="listingForm.estimated_quantity_kg"
                type="text"
                required
                placeholder="Estimasi Panen (kg)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="listingForm.min_offer_price_per_kg"
                type="text"
                required
                placeholder="Harga Min / kg"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="listingForm.size_grade"
                type="text"
                placeholder="Grade Ukuran (mis. Konsumsi 8-10)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="listingForm.harvest_window_start"
                type="date"
                required
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="listingForm.harvest_window_end"
                type="date"
                required
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Publikasikan Listing
            </button>
          </form>

          <form
            v-if="canWriteFinance"
            class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3"
            @submit.prevent="handleCreateOffer"
          >
            <h2 class="text-sm font-semibold text-white">Catat Penawaran Offtaker</h2>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <select
                v-model="offerForm.harvest_listing_id"
                required
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih Listing...</option>
                <option v-for="hl in listings" :key="hl.id" :value="hl.id">
                  {{ batchCodeById.get(hl.batch_id) ?? hl.batch_id.slice(0, 8) }} · {{ formatDecimal(hl.estimated_quantity_kg, 1) }} kg
                </option>
              </select>
              <select
                v-model="offerForm.buyer_id"
                required
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih Pembeli...</option>
                <option v-for="b in buyers" :key="b.id" :value="b.id">{{ b.name }}</option>
              </select>
              <input
                v-model="offerForm.requested_quantity_kg"
                type="text"
                required
                placeholder="Kuantitas (kg)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="offerForm.offered_price_per_kg"
                type="text"
                required
                placeholder="Harga Tawar / kg"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Simpan Penawaran
            </button>
          </form>
        </div>

        <!-- Offtake Offers Table -->
        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h2 class="text-sm font-semibold text-white">Penawaran Offtake ({{ offers.length }})</h2>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2">Pembeli</th>
                  <th class="px-4 py-2 text-right">Kuantitas</th>
                  <th class="px-4 py-2 text-right">Harga Tawar</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2 text-right">Aksi</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-for="o in offers" :key="o.id">
                  <td class="px-4 py-2.5 font-medium text-white">
                    {{ buyerNameById.get(o.buyer_id) ?? o.buyer_id }}
                  </td>
                  <td class="px-4 py-2.5 text-right tabular-nums">{{ formatDecimal(o.requested_quantity_kg, 2) }} kg</td>
                  <td class="px-4 py-2.5 text-right tabular-nums">{{ formatCurrency(o.offered_price_per_kg, o.currency) }}</td>
                  <td class="px-4 py-2.5 uppercase text-emerald-300">{{ o.status }}</td>
                  <td class="px-4 py-2.5 text-right space-x-2 whitespace-nowrap">
                    <button
                      v-if="canWriteFinance && o.status === 'pending'"
                      type="button"
                      class="rounded border border-sky-700/70 px-2 py-1 text-[11px] text-sky-300"
                      @click="handleRespondOffer(o.id, 'accept')"
                    >
                      Terima
                    </button>
                    <button
                      v-if="canWriteFinance && o.status === 'pending'"
                      type="button"
                      class="rounded border border-red-800/70 px-2 py-1 text-[11px] text-red-300"
                      @click="handleRespondOffer(o.id, 'reject')"
                    >
                      Tolak
                    </button>
                    <button
                      v-if="canWriteFinance && ['pending', 'accepted'].includes(o.status)"
                      type="button"
                      class="rounded bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white"
                      @click="fulfillForm.offer_id = o.id"
                    >
                      Fulfill Panen &rarr; Sale
                    </button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <form
            v-if="fulfillForm.offer_id"
            class="border-t border-slate-800 bg-slate-950/70 p-4 flex flex-wrap items-end gap-3"
            @submit.prevent="handleFulfillOffer(fulfillForm.offer_id)"
          >
            <input
              v-model="fulfillForm.actual_quantity_kg"
              type="text"
              placeholder="Berat aktual kg (opsional)"
              class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model="fulfillForm.headcount_removed"
              type="number"
              min="0"
              placeholder="Ekor dipanen (opsional)"
              class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <select
              v-model="fulfillForm.financial_account_id"
              class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200"
            >
              <option value="">Kredit Rekening (opsional)</option>
              <option v-for="a in accounts" :key="a.id" :value="a.id">
                {{ a.code }} · {{ a.name }}
              </option>
            </select>
            <button type="submit" class="rounded bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white">
              Selesaikan &amp; Buat Sale
            </button>
            <button type="button" class="rounded border border-slate-700 px-3 py-1.5 text-xs text-slate-300" @click="fulfillForm.offer_id = ''">
              Batal
            </button>
          </form>
        </section>

        <!-- Batch Traceability Lookup -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <h2 class="text-sm font-semibold text-white">Kartu Traceability Siklus Produksi</h2>
            <div class="flex items-center gap-2">
              <select
                v-model="traceBatchId"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih batch...</option>
                <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                  {{ b.batch_code }}
                </option>
              </select>
              <button
                type="button"
                class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white"
                @click="handleLoadTraceability"
              >
                Tampilkan Kartu
              </button>
            </div>
          </div>

          <div
            v-if="traceability"
            class="grid grid-cols-2 gap-3 sm:grid-cols-4 rounded-lg border border-slate-800 bg-slate-950/60 p-4 text-xs"
          >
            <div>
              <div class="text-slate-400">Batch &amp; Spesies</div>
              <div class="font-semibold text-white mt-0.5">{{ traceability.batch_code }} · {{ traceability.species_name }}</div>
            </div>
            <div>
              <div class="text-slate-400">Asal Bibit / Benih</div>
              <div class="font-semibold text-white mt-0.5">{{ traceability.origin_source ?? "Internal" }} ({{ traceability.origin_batch_code ?? "-" }})</div>
            </div>
            <div>
              <div class="text-slate-400">FCR / HPP Terakhir</div>
              <div class="font-semibold text-emerald-300 mt-0.5">
                FCR {{ traceability.latest_fcr ?? "—" }} · HPP {{ traceability.latest_hpp_per_kg ? formatCurrency(traceability.latest_hpp_per_kg, currency) : "—" }}
              </div>
            </div>
            <div>
              <div class="text-slate-400">Rekam Pakan / Vaksin / Foto</div>
              <div class="font-semibold text-white mt-0.5">
                {{ formatInteger(traceability.total_feed_events) }} pakan · {{ formatInteger(traceability.completed_vaccinations) }} vaksin · {{ formatInteger(traceability.attachment_count) }} berkas
              </div>
            </div>
          </div>
        </section>
      </div>

      <!-- TAB 3: SUPPLIERS, CATALOG & BUYERS -->
      <div v-else class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <form
            v-if="canWriteFinance"
            class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3"
            @submit.prevent="handleCreateSupplier"
          >
            <h2 class="text-sm font-semibold text-white">Tambah Pemasok Input</h2>
            <div class="grid grid-cols-2 gap-3">
              <input v-model="supplierForm.code" type="text" required placeholder="Kode (SUP-01)" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
              <input v-model="supplierForm.name" type="text" required placeholder="Nama Pemasok" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
              <select v-model="supplierForm.category" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200">
                <option value="feed">Pakan</option>
                <option value="forage">Hijauan</option>
                <option value="vitamin_vaccine">Vitamin &amp; Vaksin</option>
                <option value="disinfectant">Desinfektan</option>
                <option value="equipment">Peralatan</option>
                <option value="stock">Bibit / DOC / Benih</option>
              </select>
              <input v-model="supplierForm.phone" type="text" placeholder="Telepon / WA" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
            </div>
            <button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white">
              Simpan Pemasok
            </button>
          </form>

          <form
            v-if="canWriteFinance"
            class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3"
            @submit.prevent="handleCreateBuyer"
          >
            <h2 class="text-sm font-semibold text-white">Tambah Pembeli / Offtaker</h2>
            <div class="grid grid-cols-2 gap-3">
              <input v-model="buyerForm.code" type="text" required placeholder="Kode (BYR-01)" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
              <input v-model="buyerForm.name" type="text" required placeholder="Nama Pembeli" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
              <select v-model="buyerForm.buyer_type" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200">
                <option value="collector">Pengepul</option>
                <option value="market">Pasar Induk</option>
                <option value="cooperative">Koperasi</option>
                <option value="slaughterhouse">RPH / RPA</option>
                <option value="processor">Pengolah</option>
                <option value="horeca">Horeca</option>
              </select>
              <input v-model="buyerForm.region" type="text" placeholder="Wilayah" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
            </div>
            <button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white">
              Simpan Pembeli
            </button>
          </form>
        </div>

        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <h2 class="text-sm font-semibold text-white">Katalog Item Pemasok ({{ catalogItems.length }})</h2>
            <select v-model="selectedSupplierId" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200">
              <option value="" disabled>Pilih pemasok...</option>
              <option v-for="s in suppliers" :key="s.id" :value="s.id">{{ s.name }}</option>
            </select>
          </div>
          <form
            v-if="canWriteFinance && selectedSupplierId"
            class="grid grid-cols-1 gap-3 sm:grid-cols-5"
            @submit.prevent="handleCreateCatalogItem"
          >
            <input v-model="catalogForm.sku" type="text" required placeholder="SKU" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
            <input v-model="catalogForm.name" type="text" required placeholder="Nama Item" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
            <select v-model="catalogForm.feed_product_id" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200">
              <option value="">Tautkan SKU Gudang (opsional)</option>
              <option v-for="fp in operations.feedProducts.value" :key="fp.id" :value="fp.id">{{ fp.name }}</option>
            </select>
            <input v-model="catalogForm.indicative_price" type="text" required placeholder="Harga Indikatif" class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200" />
            <button type="submit" class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white">
              Tambah Katalog
            </button>
          </form>
          <div class="grid gap-3 sm:grid-cols-3 text-xs">
            <div v-for="c in catalogItems" :key="c.id" class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="font-semibold text-white">{{ c.name }} ({{ c.sku }})</div>
              <div class="text-slate-400 mt-1">MOQ {{ formatDecimal(c.moq, 1) }} {{ c.unit }} · {{ formatCurrency(c.indicative_price, c.currency) }}</div>
            </div>
          </div>
        </section>
      </div>
    </template>
  </div>
</template>
