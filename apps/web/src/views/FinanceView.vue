<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import {
  formatCurrency,
  formatDate,
  formatDateTime,
  formatDecimal,
  generateUuid,
  todayDateInput,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  BatchFinancialSummaryResponse,
  ExpenseDto,
  FinancialAccountDto,
  FinancialLedgerEntryDto,
  ProductionOutputDto,
  SaleDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const toast = ref<UiToast | null>(null);

const expenses = ref<ExpenseDto[]>([]);
const sales = ref<SaleDto[]>([]);
const accounts = ref<FinancialAccountDto[]>([]);
const selectedAccountId = ref<string>("");
const accountLedger = ref<FinancialLedgerEntryDto[]>([]);
const batchFilter = ref<string>("ALL");
const summaryBatchId = ref<string>("");
const summary = ref<BatchFinancialSummaryResponse | null>(null);
const batchOutputs = ref<ProductionOutputDto[]>([]);

const canWriteFinance = computed(() => auth.hasPermission("finance.write"));
const currency = computed(
  () => auth.activeOrganization.value?.default_currency ?? "IDR",
);

const batchById = computed(
  () => new Map(operations.batchSummaries.value.map((b) => [b.id, b])),
);
const categoryById = computed(
  () => new Map(operations.expenseCategories.value.map((c) => [c.id, c])),
);

const filteredExpenses = computed(() => {
  if (batchFilter.value === "ALL") return expenses.value;
  return expenses.value.filter((e) => e.batch_id === batchFilter.value);
});

const filteredSales = computed(() => {
  if (batchFilter.value === "ALL") return sales.value;
  return sales.value.filter((s) => s.batch_id === batchFilter.value);
});

const expenseForm = reactive({
  category_id: "",
  batch_id: "",
  farm_id: "",
  financial_account_id: "",
  description: "",
  quantity: "1",
  unit_cost: "",
  currency: "IDR",
  expense_date: "",
});
const savingExpense = ref(false);

const saleForm = reactive({
  batch_id: "",
  financial_account_id: "",
  sale_date: "",
  buyer_name: "",
  currency: "IDR",
  notes: "",
  items: [
    {
      production_output_id: "",
      description: "",
      quantity: "",
      unit: "kg",
      unit_price: "",
    },
  ],
});
const savingSale = ref(false);

const accountForm = reactive({
  code: "",
  name: "",
  account_type: "bank",
  opening_balance: "0",
  notes: "",
});
const savingAccount = ref(false);

const transferForm = reactive({
  from_account_id: "",
  to_account_id: "",
  amount: "",
  notes: "",
});
const transferringFunds = ref(false);

async function loadPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    const [expRes, salesRes, accRes] = await Promise.allSettled([
      operations.services.finance.listExpenses({ limit: 100 }),
      operations.services.finance.listSales({ limit: 100 }),
      operations.services.finance.listAccounts(),
    ]);
    expenses.value = expRes.status === "fulfilled" ? expRes.value : [];
    sales.value = salesRes.status === "fulfilled" ? salesRes.value : [];
    accounts.value = accRes.status === "fulfilled" ? accRes.value : [];
    if (!selectedAccountId.value && accounts.value[0]) {
      selectedAccountId.value = accounts.value[0].id;
    }
    if (!transferForm.from_account_id && accounts.value[0]) {
      transferForm.from_account_id = accounts.value[0].id;
    }
    if (!transferForm.to_account_id && accounts.value[1]) {
      transferForm.to_account_id = accounts.value[1].id;
    }

    if (!expenseForm.category_id && operations.expenseCategories.value[0]) {
      expenseForm.category_id = operations.expenseCategories.value[0].id;
    }
    if (!saleForm.batch_id && operations.batchSummaries.value[0]) {
      saleForm.batch_id = operations.batchSummaries.value[0].id;
    }
    if (!summaryBatchId.value && operations.batchSummaries.value[0]) {
      summaryBatchId.value = operations.batchSummaries.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat data keuangan.",
    };
  } finally {
    loading.value = false;
  }
}

watch(selectedAccountId, async (accountId) => {
  accountLedger.value = [];
  if (!accountId || !auth.hasOrganization.value) return;
  try {
    accountLedger.value = await operations.services.finance.listAccountLedger(
      accountId,
      { limit: 50 },
    );
  } catch {
    accountLedger.value = [];
  }
});

async function handleCreateAccount() {
  if (!accountForm.code.trim() || !accountForm.name.trim()) {
    toast.value = { type: "error", message: "Kode dan nama rekening wajib diisi." };
    return;
  }
  savingAccount.value = true;
  try {
    await operations.services.finance.createAccount({
      code: accountForm.code.trim(),
      name: accountForm.name.trim(),
      account_type: accountForm.account_type,
      currency: currency.value,
      opening_balance: accountForm.opening_balance.trim() || "0",
      notes: accountForm.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    accountForm.code = "";
    accountForm.name = "";
    accountForm.opening_balance = "0";
    accountForm.notes = "";
    toast.value = { type: "success", message: "Rekening keuangan ditambahkan." };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat rekening.",
    };
  } finally {
    savingAccount.value = false;
  }
}

async function handleTransferFunds() {
  if (!transferForm.from_account_id || !transferForm.to_account_id || !transferForm.amount.trim()) {
    toast.value = { type: "error", message: "Pilih rekening asal, tujuan, dan jumlah transfer." };
    return;
  }
  transferringFunds.value = true;
  try {
    await operations.services.finance.transferFunds({
      from_account_id: transferForm.from_account_id,
      to_account_id: transferForm.to_account_id,
      amount: transferForm.amount.trim(),
      notes: transferForm.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    transferForm.amount = "";
    transferForm.notes = "";
    toast.value = { type: "success", message: "Transfer saldo antar rekening tercatat." };
    await loadPage();
    if (selectedAccountId.value) {
      accountLedger.value = await operations.services.finance.listAccountLedger(
        selectedAccountId.value,
        { limit: 50 },
      );
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal transfer antar rekening.",
    };
  } finally {
    transferringFunds.value = false;
  }
}

watch(summaryBatchId, async (batchId) => {
  summary.value = null;
  if (!batchId || !auth.hasOrganization.value) return;
  try {
    summary.value =
      await operations.services.finance.getBatchFinancialSummary(batchId);
  } catch {
    summary.value = null;
  }
});

watch(
  () => saleForm.batch_id,
  async (batchId) => {
    batchOutputs.value = [];
    if (!batchId || !auth.hasOrganization.value) return;
    try {
      batchOutputs.value = await operations.services.production.listOutputs(
        batchId,
        { limit: 50 },
      );
    } catch {
      batchOutputs.value = [];
    }
  },
);

async function handleRecordExpense() {
  if (!expenseForm.description.trim() || !expenseForm.unit_cost.trim() || !expenseForm.quantity.trim()) {
    toast.value = {
      type: "error",
      message: "Deskripsi, kuantitas, dan harga satuan biaya wajib diisi.",
    };
    return;
  }
  savingExpense.value = true;
  try {
    await operations.services.finance.recordExpense({
      category_id: expenseForm.category_id || null,
      batch_id: expenseForm.batch_id || null,
      farm_id: expenseForm.farm_id || null,
      financial_account_id: expenseForm.financial_account_id || null,
      description: expenseForm.description.trim(),
      quantity: expenseForm.quantity.trim(),
      unit_cost: expenseForm.unit_cost.trim(),
      currency: expenseForm.currency || currency.value,
      expense_date: expenseForm.expense_date || todayDateInput(),
      idempotency_key: generateUuid(),
    });
    expenseForm.description = "";
    expenseForm.quantity = "1";
    expenseForm.unit_cost = "";
    toast.value = { type: "success", message: "Biaya operasional tercatat." };
    await loadPage();
    if (summaryBatchId.value) {
      summary.value = await operations.services.finance.getBatchFinancialSummary(
        summaryBatchId.value,
      );
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat biaya.",
    };
  } finally {
    savingExpense.value = false;
  }
}

function addSaleItem() {
  saleForm.items.push({
    production_output_id: "",
    description: "",
    quantity: "",
    unit: "kg",
    unit_price: "",
  });
}

async function handleRecordSale() {
  if (!saleForm.batch_id) {
    toast.value = { type: "error", message: "Pilih batch untuk penjualan." };
    return;
  }
  const items = saleForm.items
    .filter((i) => i.description.trim() && i.quantity.trim() && i.unit_price.trim())
    .map((i) => ({
      production_output_id: i.production_output_id || null,
      description: i.description.trim(),
      quantity: i.quantity.trim(),
      unit: i.unit || "kg",
      unit_price: i.unit_price.trim(),
    }));
  if (items.length === 0) {
    toast.value = { type: "error", message: "Minimal 1 item penjualan valid wajib diisi." };
    return;
  }
  savingSale.value = true;
  try {
    await operations.services.finance.recordSale({
      batch_id: saleForm.batch_id,
      financial_account_id: saleForm.financial_account_id || null,
      sale_date: saleForm.sale_date || todayDateInput(),
      buyer_name: saleForm.buyer_name.trim() || null,
      currency: saleForm.currency || currency.value,
      notes: saleForm.notes.trim() || null,
      idempotency_key: generateUuid(),
      items,
    });
    saleForm.buyer_name = "";
    saleForm.notes = "";
    saleForm.items = [
      {
        production_output_id: "",
        description: "",
        quantity: "",
        unit: "kg",
        unit_price: "",
      },
    ];
    toast.value = { type: "success", message: "Penjualan berhasil dicatat." };
    await loadPage();
    if (summaryBatchId.value) {
      summary.value = await operations.services.finance.getBatchFinancialSummary(
        summaryBatchId.value,
      );
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat penjualan.",
    };
  } finally {
    savingSale.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadPage();
});

onMounted(() => {
  const today = todayDateInput();
  if (!expenseForm.expense_date) expenseForm.expense_date = today;
  if (!saleForm.sale_date) saleForm.sale_date = today;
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
          Keuangan, Biaya, Penjualan &amp; HPP
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Catat pengeluaran per batch/farm, pendapatan panen, dan tinjau laba bersih serta HPP.
        </p>
      </div>
      <div class="flex items-center gap-3">
        <select
          v-model="batchFilter"
          aria-label="Filter Batch Keuangan"
          class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-slate-200"
        >
          <option value="ALL">Semua Batch</option>
          <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
            {{ b.batch_code }}
          </option>
        </select>
        <button
          type="button"
          :disabled="loading"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
          @click="loadPage"
        >
          Muat Ulang
        </button>
      </div>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengakses Data Keuangan" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <!-- Batch Financial Summary -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-sm font-semibold text-white">Ringkasan HPP &amp; Laba Rugi Batch</h2>
          <select
            v-model="summaryBatchId"
            aria-label="Pilih Batch Ringkasan"
            class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-slate-200"
          >
            <option value="" disabled>Pilih batch...</option>
            <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
              {{ b.batch_code }} ({{ b.status }})
            </option>
          </select>
        </div>

        <div v-if="summary" class="mt-4 grid grid-cols-2 gap-4 sm:grid-cols-5">
          <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <div class="text-xs text-slate-400">Total Biaya</div>
            <div class="mt-1 text-base font-bold text-white tabular-nums">
              {{ formatCurrency(summary.pnl.value.total_cost, currency) }}
            </div>
          </div>
          <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <div class="text-xs text-slate-400">Total Penjualan</div>
            <div class="mt-1 text-base font-bold text-emerald-300 tabular-nums">
              {{ formatCurrency(summary.pnl.value.total_revenue, currency) }}
            </div>
          </div>
          <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <div class="text-xs text-slate-400">Laba Bersih</div>
            <div class="mt-1 text-base font-bold text-white tabular-nums">
              {{ formatCurrency(summary.pnl.value.net_profit, currency) }}
            </div>
          </div>
          <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <div class="text-xs text-slate-400">HPP / kg Hidup</div>
            <div class="mt-1 text-base font-bold text-slate-100 tabular-nums">
              {{ summary.hpp_per_kg_live ? formatCurrency(summary.hpp_per_kg_live.value, currency) : "—" }}
            </div>
          </div>
          <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
            <div class="text-xs text-slate-400">Biaya Pakan</div>
            <div class="mt-1 text-base font-bold text-slate-100 tabular-nums">
              {{ formatCurrency(summary.costs.feed_cost, currency) }}
            </div>
          </div>
        </div>
        <p v-else class="mt-3 text-xs text-slate-500">
          Pilih batch untuk melihat ringkasan HPP dan P&amp;L.
        </p>
      </section>

      <!-- Forms: Expense + Sale -->
      <div v-if="canWriteFinance" class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
          <h2 class="text-sm font-semibold text-white">Catat Biaya / Pengeluaran</h2>
          <form class="mt-4 space-y-3" @submit.prevent="handleRecordExpense">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kategori</label>
                <select
                  v-model="expenseForm.category_id"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option value="">Umum</option>
                  <option
                    v-for="c in operations.expenseCategories.value"
                    :key="c.id"
                    :value="c.id"
                  >
                    {{ c.name }}
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Alokasi Batch (opsional)</label>
                <select
                  v-model="expenseForm.batch_id"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option value="">Umum / Overhead</option>
                  <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                    {{ b.batch_code }}
                  </option>
                </select>
              </div>
            </div>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Rekening Kas / Bank (opsional)</label>
                <select
                  v-model="expenseForm.financial_account_id"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option value="">Tanpa mutasi rekening</option>
                  <option v-for="a in accounts" :key="a.id" :value="a.id">
                    {{ a.code }} · {{ a.name }} ({{ formatCurrency(a.current_balance, a.currency) }})
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Deskripsi Pengeluaran *</label>
                <input
                  v-model="expenseForm.description"
                  type="text"
                  required
                  placeholder="Pembelian vitamin / listrik pompa"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kuantitas *</label>
                <input
                  v-model="expenseForm.quantity"
                  type="text"
                  inputmode="decimal"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Harga Satuan *</label>
                <input
                  v-model="expenseForm.unit_cost"
                  type="text"
                  inputmode="decimal"
                  required
                  placeholder="250000"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Tanggal</label>
                <input
                  v-model="expenseForm.expense_date"
                  type="date"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <button
              type="submit"
              :disabled="savingExpense"
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingExpense ? "Menyimpan..." : "Simpan Biaya" }}
            </button>
          </form>
        </section>

        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
          <h2 class="text-sm font-semibold text-white">Catat Penjualan Panen</h2>
          <form class="mt-4 space-y-3" @submit.prevent="handleRecordSale">
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Batch *</label>
                <select
                  v-model="saleForm.batch_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                    {{ b.batch_code }}
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Pembeli</label>
                <input
                  v-model="saleForm.buyer_name"
                  type="text"
                  placeholder="PT Mitra Panen"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Tanggal</label>
                <input
                  v-model="saleForm.sale_date"
                  type="date"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>

            <div>
              <label class="mb-1 block text-xs text-slate-400">Kredit Rekening (opsional)</label>
              <select
                v-model="saleForm.financial_account_id"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="">Tanpa mutasi rekening</option>
                <option v-for="a in accounts" :key="a.id" :value="a.id">
                  {{ a.code }} · {{ a.name }} ({{ formatCurrency(a.current_balance, a.currency) }})
                </option>
              </select>
            </div>

            <div class="space-y-2">
              <div class="flex items-center justify-between text-xs text-slate-400">
                <span>Item Penjualan</span>
                <button
                  type="button"
                  class="text-emerald-400 hover:text-emerald-300"
                  @click="addSaleItem"
                >
                  + Tambah Item
                </button>
              </div>
              <div
                v-for="(item, idx) in saleForm.items"
                :key="idx"
                class="grid grid-cols-12 gap-2"
              >
                <input
                  v-model="item.description"
                  type="text"
                  placeholder="Deskripsi item *"
                  class="col-span-4 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
                <select
                  v-model="item.production_output_id"
                  class="col-span-3 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                >
                  <option value="">Tautkan Output...</option>
                  <option v-for="o in batchOutputs" :key="o.id" :value="o.id">
                    {{ formatDecimal(o.quantity, 1) }} {{ o.unit }}
                  </option>
                </select>
                <input
                  v-model="item.quantity"
                  type="text"
                  inputmode="decimal"
                  placeholder="Qty"
                  class="col-span-2 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
                <input
                  v-model="item.unit_price"
                  type="text"
                  inputmode="decimal"
                  placeholder="Harga"
                  class="col-span-3 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
              </div>
            </div>

            <button
              type="submit"
              :disabled="savingSale"
              class="w-full rounded-lg border border-emerald-700 bg-emerald-950/60 px-4 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-900/50 disabled:opacity-50"
            >
              {{ savingSale ? "Menyimpan..." : "Simpan Penjualan" }}
            </button>
          </form>
        </section>
      </div>

      <!-- Financial Accounts & Immutable Ledger -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-5">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-sm font-semibold text-white">Rekening Kas, Bank &amp; Buku Besar Operasional</h2>
            <p class="text-xs text-slate-400">
              Mutasi saldo dari biaya, penjualan, PO, dan transfer internal terekam append-only.
            </p>
          </div>
        </div>

        <div class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <button
            v-for="acc in accounts"
            :key="acc.id"
            type="button"
            class="rounded-xl border p-4 text-left transition-colors"
            :class="
              selectedAccountId === acc.id
                ? 'border-emerald-600 bg-emerald-950/30'
                : 'border-slate-800 bg-slate-950/60 hover:border-slate-700'
            "
            @click="selectedAccountId = acc.id"
          >
            <div class="flex items-center justify-between text-[11px] uppercase text-slate-400">
              <span>{{ acc.code }} · {{ acc.account_type }}</span>
              <span v-if="!acc.is_active" class="text-red-400">Nonaktif</span>
            </div>
            <div class="mt-1 text-sm font-semibold text-white">{{ acc.name }}</div>
            <div class="mt-2 text-lg font-bold text-emerald-300 tabular-nums">
              {{ formatCurrency(acc.current_balance, acc.currency) }}
            </div>
          </button>
        </div>

        <div v-if="canWriteFinance" class="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <form
            class="rounded-lg border border-slate-800 bg-slate-950/60 p-4 space-y-3"
            @submit.prevent="handleCreateAccount"
          >
            <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-300">Tambah Rekening</h3>
            <div class="grid grid-cols-2 gap-2">
              <input v-model="accountForm.code" type="text" required placeholder="Kode (KAS-01)" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <input v-model="accountForm.name" type="text" required placeholder="Nama Rekening" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <select v-model="accountForm.account_type" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200">
                <option value="cash">Kas Tunai</option>
                <option value="bank">Bank</option>
                <option value="e_wallet">E-Wallet</option>
                <option value="other">Lainnya</option>
              </select>
              <input v-model="accountForm.opening_balance" type="text" inputmode="decimal" placeholder="Saldo Awal" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
            </div>
            <button type="submit" :disabled="savingAccount" class="rounded bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500">
              {{ savingAccount ? "Menyimpan..." : "Buat Rekening" }}
            </button>
          </form>

          <form
            class="rounded-lg border border-slate-800 bg-slate-950/60 p-4 space-y-3"
            @submit.prevent="handleTransferFunds"
          >
            <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-300">Transfer Antar Rekening</h3>
            <div class="grid grid-cols-2 gap-2">
              <select v-model="transferForm.from_account_id" required class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200">
                <option value="" disabled>Rekening Asal</option>
                <option v-for="a in accounts" :key="a.id" :value="a.id">{{ a.code }} · {{ a.name }}</option>
              </select>
              <select v-model="transferForm.to_account_id" required class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200">
                <option value="" disabled>Rekening Tujuan</option>
                <option v-for="a in accounts" :key="a.id" :value="a.id">{{ a.code }} · {{ a.name }}</option>
              </select>
              <input v-model="transferForm.amount" type="text" inputmode="decimal" required placeholder="Jumlah transfer" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <input v-model="transferForm.notes" type="text" placeholder="Catatan transfer" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
            </div>
            <button type="submit" :disabled="transferringFunds" class="rounded border border-emerald-700 bg-emerald-950/60 px-3 py-1.5 text-xs font-semibold text-emerald-300 hover:bg-emerald-900/50">
              {{ transferringFunds ? "Memproses..." : "Transfer Dana" }}
            </button>
          </form>
        </div>

        <div v-if="selectedAccountId" class="overflow-x-auto rounded-lg border border-slate-800">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-3 py-2">Waktu</th>
                <th class="px-3 py-2">Tipe</th>
                <th class="px-3 py-2">Referensi / Catatan</th>
                <th class="px-3 py-2 text-right">Mutasi</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="accountLedger.length === 0">
                <td colspan="4" class="px-3 py-4 text-center text-slate-500">
                  Belum ada transaksi pada buku besar rekening ini.
                </td>
              </tr>
              <tr v-for="entry in accountLedger" :key="entry.id">
                <td class="px-3 py-2 whitespace-nowrap text-slate-400">{{ formatDateTime(entry.occurred_at) }}</td>
                <td class="px-3 py-2 uppercase font-medium">{{ entry.entry_type }}</td>
                <td class="px-3 py-2 text-slate-300">
                  {{ entry.reference_type ?? "manual" }} · {{ entry.notes ?? "—" }}
                </td>
                <td
                  class="px-3 py-2 text-right font-semibold tabular-nums"
                  :class="entry.amount.startsWith('-') ? 'text-red-300' : 'text-emerald-300'"
                >
                  {{ formatCurrency(entry.amount, currency) }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- History Tables -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h3 class="text-sm font-semibold text-white">
              Riwayat Pengeluaran ({{ filteredExpenses.length }})
            </h3>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2.5">Tanggal</th>
                  <th class="px-4 py-2.5">Kategori / Batch</th>
                  <th class="px-4 py-2.5">Keterangan</th>
                  <th class="px-4 py-2.5 text-right">Total</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="filteredExpenses.length === 0">
                  <td colspan="4" class="px-4 py-6 text-center text-slate-500">
                    Belum ada catatan biaya.
                  </td>
                </tr>
                <tr v-for="e in filteredExpenses" :key="e.id">
                  <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDate(e.expense_date) }}</td>
                  <td class="px-4 py-2.5">
                    <div class="font-medium text-white">
                      {{ (e.category_id && categoryById.get(e.category_id)?.name) || "Umum" }}
                    </div>
                    <div class="text-[11px] text-slate-400">
                      {{ e.batch_id ? (batchById.get(e.batch_id)?.batch_code ?? e.batch_id.slice(0, 8)) : "Overhead" }}
                    </div>
                  </td>
                  <td class="px-4 py-2.5 text-slate-300">
                    {{ e.description }}
                  </td>
                  <td class="px-4 py-2.5 text-right font-semibold text-white tabular-nums">
                    {{ formatCurrency(e.total_amount, e.currency) }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h3 class="text-sm font-semibold text-white">
              Riwayat Penjualan ({{ filteredSales.length }})
            </h3>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2.5">Tanggal</th>
                  <th class="px-4 py-2.5">Batch</th>
                  <th class="px-4 py-2.5">Pembeli</th>
                  <th class="px-4 py-2.5 text-right">Total</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="filteredSales.length === 0">
                  <td colspan="4" class="px-4 py-6 text-center text-slate-500">
                    Belum ada catatan penjualan.
                  </td>
                </tr>
                <tr v-for="s in filteredSales" :key="s.id">
                  <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDate(s.sale_date) }}</td>
                  <td class="px-4 py-2.5 font-medium text-white">
                    {{ batchById.get(s.batch_id)?.batch_code ?? s.batch_id.slice(0, 8) }}
                  </td>
                  <td class="px-4 py-2.5 text-slate-300">{{ s.buyer_name ?? "—" }}</td>
                  <td class="px-4 py-2.5 text-right font-semibold text-emerald-300 tabular-nums">
                    {{ formatCurrency(s.total_amount, s.currency) }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </template>
  </div>
</template>
