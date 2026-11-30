<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import { RouterLink } from "vue-router";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import MetricCard from "@/components/MetricCard.vue";
import { formatCurrency, formatDate, formatDateTime, formatDecimal, formatInteger } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  AnalyticsComparisonsDto,
  CalculationResultBreakEvenSimulation,
  CalculationRunDto,
  FeedStockProjectionItemDto,
  OrganizationOverviewDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const toast = ref<UiToast | null>(null);

const overview = ref<OrganizationOverviewDto | null>(null);
const comparisons = ref<AnalyticsComparisonsDto | null>(null);
const projections = ref<FeedStockProjectionItemDto[]>([]);
const calculationRuns = ref<CalculationRunDto[]>([]);

const currency = computed(
  () => auth.activeOrganization.value?.default_currency ?? "IDR",
);

const projectionFilter = reactive({
  lead_time_days: 3,
  safety_stock_days: 4,
});

const runFilter = reactive({
  calculation_type: "",
  limit: 60,
});

const breakEvenForm = reactive({
  batch_id: "",
  projected_additional_cost: "0",
  sellable_quantity_override: "",
  target_margins_csv: "10, 20, 30",
});
const simBreakEven = ref<CalculationResultBreakEvenSimulation | null>(null);
const simulating = ref(false);
const persistingSnapshot = ref(false);

async function loadAnalytics() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    const [ovRes, cmpRes, projRes, runsRes] = await Promise.allSettled([
      operations.services.analytics.getOverview(),
      operations.services.analytics.getComparisons(),
      operations.services.analytics.listFeedStockProjections({
        lead_time_days: projectionFilter.lead_time_days,
        safety_stock_days: projectionFilter.safety_stock_days,
      }),
      operations.services.analytics.listCalculationRuns({
        calculation_type: runFilter.calculation_type || undefined,
        limit: runFilter.limit,
      }),
    ]);

    if (ovRes.status === "fulfilled") overview.value = ovRes.value;
    if (cmpRes.status === "fulfilled") comparisons.value = cmpRes.value;
    if (projRes.status === "fulfilled") projections.value = projRes.value;
    if (runsRes.status === "fulfilled") calculationRuns.value = runsRes.value;

    if (!breakEvenForm.batch_id && operations.batchSummaries.value[0]) {
      breakEvenForm.batch_id = operations.batchSummaries.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat analitik organisasi.",
    };
  } finally {
    loading.value = false;
  }
}

async function refreshProjections() {
  if (!auth.hasOrganization.value) return;
  try {
    projections.value =
      await operations.services.analytics.listFeedStockProjections({
        lead_time_days: projectionFilter.lead_time_days,
        safety_stock_days: projectionFilter.safety_stock_days,
      });
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghitung proyeksi stok.",
    };
  }
}

async function refreshCalculationRuns() {
  if (!auth.hasOrganization.value) return;
  try {
    calculationRuns.value =
      await operations.services.analytics.listCalculationRuns({
        calculation_type: runFilter.calculation_type || undefined,
        limit: runFilter.limit,
      });
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat riwayat calculation runs.",
    };
  }
}

async function handleSimulateBreakEven() {
  if (!breakEvenForm.batch_id) {
    toast.value = { type: "error", message: "Pilih batch terlebih dahulu." };
    return;
  }
  const margins = breakEvenForm.target_margins_csv
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
  simulating.value = true;
  try {
    simBreakEven.value =
      await operations.services.analytics.simulateBatchBreakEven(
        breakEvenForm.batch_id,
        {
          projected_additional_cost:
            breakEvenForm.projected_additional_cost.trim() || "0",
          sellable_quantity_override:
            breakEvenForm.sellable_quantity_override.trim() || null,
          target_margin_percents: margins.length > 0 ? margins : null,
        },
      );
  } catch (err) {
    toast.value = {
      type: "error",
      message:
        err instanceof Error ? err.message : "Gagal menjalankan simulasi harga impas.",
    };
  } finally {
    simulating.value = false;
  }
}

async function handlePersistSnapshot() {
  if (!breakEvenForm.batch_id) return;
  persistingSnapshot.value = true;
  try {
    const res = await operations.services.analytics.persistBatchSnapshot(
      breakEvenForm.batch_id,
    );
    toast.value = {
      type: "success",
      message: `${res.inserted_runs} snapshot kalkulasi batch tersimpan untuk ${formatDate(res.snapshot_date)}.`,
    };
    await refreshCalculationRuns();
  } catch (err) {
    toast.value = {
      type: "error",
      message:
        err instanceof Error ? err.message : "Gagal menyimpan snapshot batch.",
    };
  } finally {
    persistingSnapshot.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadAnalytics();
});

onMounted(() => {
  if (auth.hasOrganization.value) void loadAnalytics();
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) void loadAnalytics();
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Analitik Lintas Unit, Proyeksi Pakan &amp; Harga Impas
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Perbandingan performa antar farm/kandang/siklus, proyeksi reorder stok 7 hari, simulasi BEP, dan log kalkulasi berversi.
        </p>
      </div>
      <button
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
        @click="loadAnalytics"
      >
        {{ loading ? "Memuat..." : "Segarkan Analitik" }}
      </button>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengakses Analitik" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <!-- KPI Overview -->
      <section v-if="overview" class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <MetricCard
          label="Populasi Hidup Aktif"
          :value="`${formatInteger(overview.total_alive_population)} ekor`"
          :hint="`${formatInteger(overview.active_batches)} batch aktif · ${formatInteger(overview.active_enclosures)} kandang`"
        />
        <MetricCard
          label="Estimasi Biomassa Total"
          :value="`${formatDecimal(overview.total_estimated_biomass_kg, 2)} kg`"
          :hint="`${formatInteger(overview.active_farms)} farm aktif`"
        />
        <MetricCard
          label="Stok Gudang Total"
          :value="`${formatDecimal(overview.total_inventory_kg, 2)} kg`"
          hint="Seluruh lot pakan aktif"
        />
        <MetricCard
          label="Notifikasi &amp; Sync"
          :value="`${formatInteger(overview.unread_notifications)} belum dibaca`"
          :hint="`${formatInteger(overview.unresolved_sync_conflicts)} konflik sync menunggu`"
        />
      </section>

      <!-- Break-Even Simulator & Persist Snapshot -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-base font-semibold text-white">
              Simulasi Harga Impas (Break-Even) &amp; Snapshot Audit
            </h2>
            <p class="text-xs text-slate-400">
              Hitung HPP impas serta rekomendasi harga jual target margin (persen keuntungan) berdasarkan biaya aktual.
            </p>
          </div>
          <button
            type="button"
            :disabled="persistingSnapshot || !breakEvenForm.batch_id"
            class="rounded-lg border border-emerald-700/70 bg-emerald-950/60 px-3 py-1.5 text-xs font-semibold text-emerald-300 hover:bg-emerald-900/50 disabled:opacity-50"
            @click="handlePersistSnapshot"
          >
            {{ persistingSnapshot ? "Menyimpan..." : "Simpan Snapshot Hari Ini" }}
          </button>
        </div>

        <form
          class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5"
          @submit.prevent="handleSimulateBreakEven"
        >
          <div>
            <label class="mb-1 block text-xs text-slate-400">Batch</label>
            <select
              v-model="breakEvenForm.batch_id"
              required
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="" disabled>Pilih batch...</option>
              <option v-for="b in operations.batchSummaries.value" :key="b.id" :value="b.id">
                {{ b.batch_code }} ({{ b.status }})
              </option>
            </select>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Proyeksi Biaya Tambahan</label>
            <input
              v-model="breakEvenForm.projected_additional_cost"
              type="text"
              inputmode="decimal"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Kuantitas Jual Override (kg/unit)</label>
            <input
              v-model="breakEvenForm.sellable_quantity_override"
              type="text"
              inputmode="decimal"
              placeholder="otomatis dari biomassa"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Target Margin (%)</label>
            <input
              v-model="breakEvenForm.target_margins_csv"
              type="text"
              placeholder="10, 20, 30"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div class="flex items-end">
            <button
              type="submit"
              :disabled="simulating"
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ simulating ? "Menghitung..." : "Simulasikan BEP" }}
            </button>
          </div>
        </form>

        <div
          v-if="simBreakEven"
          class="rounded-lg border border-slate-800 bg-slate-950/60 p-4 space-y-3"
        >
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-4 text-xs">
            <div>
              <div class="text-slate-400">Biaya s/d Saat Ini</div>
              <div class="mt-0.5 font-semibold text-white">
                {{ formatCurrency(simBreakEven.value.total_cost_to_date, currency) }}
              </div>
            </div>
            <div>
              <div class="text-slate-400">Proyeksi Total Biaya</div>
              <div class="mt-0.5 font-semibold text-white">
                {{ formatCurrency(simBreakEven.value.total_projected_cost, currency) }}
              </div>
            </div>
            <div>
              <div class="text-slate-400">Impas Aktual / unit</div>
              <div class="mt-0.5 font-semibold text-amber-300">
                {{ formatCurrency(simBreakEven.value.current_break_even_price, currency) }}
              </div>
            </div>
            <div>
              <div class="text-slate-400">Impas Proyeksi / unit</div>
              <div class="mt-0.5 font-semibold text-emerald-300">
                {{ formatCurrency(simBreakEven.value.projected_break_even_price, currency) }}
              </div>
            </div>
          </div>

          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="py-1.5 pr-3">Target Margin</th>
                  <th class="py-1.5 pr-3 text-right">Harga Jual Min/unit</th>
                  <th class="py-1.5 pr-3 text-right">Proyeksi Omzet</th>
                  <th class="py-1.5 text-right">Proyeksi Laba</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800 text-slate-200">
                <tr v-for="t in simBreakEven.value.target_prices" :key="t.target_margin_percent">
                  <td class="py-1.5 pr-3 font-medium">{{ formatDecimal(t.target_margin_percent, 1) }}%</td>
                  <td class="py-1.5 pr-3 text-right font-semibold text-emerald-300">
                    {{ formatCurrency(t.selling_price_per_unit, currency) }}
                  </td>
                  <td class="py-1.5 pr-3 text-right">
                    {{ formatCurrency(t.projected_revenue, currency) }}
                  </td>
                  <td class="py-1.5 text-right">
                    {{ formatCurrency(t.projected_profit, currency) }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>

      <!-- Feed Stock Projections -->
      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-5 py-3">
          <div>
            <h2 class="text-sm font-semibold text-white">
              Proyeksi Stok Pakan 7 Hari &amp; Reorder Point
            </h2>
            <p class="text-xs text-slate-400">
              Estimasi kebutuhan mingguan berdasarkan pemakaian 7 hari terakhir + waktu tunggu (lead time).
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2 text-xs">
            <label class="flex items-center gap-1.5 text-slate-400">
              Lead Time (hr):
              <input
                v-model.number="projectionFilter.lead_time_days"
                type="number"
                min="0"
                class="w-16 rounded border border-slate-700 bg-slate-950 px-2 py-1 text-slate-200"
              />
            </label>
            <label class="flex items-center gap-1.5 text-slate-400">
              Safety (hr):
              <input
                v-model.number="projectionFilter.safety_stock_days"
                type="number"
                min="0"
                class="w-16 rounded border border-slate-700 bg-slate-950 px-2 py-1 text-slate-200"
              />
            </label>
            <button
              type="button"
              class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1 text-slate-200 hover:bg-slate-700"
              @click="refreshProjections"
            >
              Hitung Ulang
            </button>
          </div>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Gudang &amp; Produk</th>
                <th class="px-4 py-2.5 text-right">Stok Tersedia</th>
                <th class="px-4 py-2.5 text-right">Pakai / Hari</th>
                <th class="px-4 py-2.5 text-right">Kebutuhan 7 Hr</th>
                <th class="px-4 py-2.5 text-right">Hari Cukup</th>
                <th class="px-4 py-2.5 text-right">Reorder Point</th>
                <th class="px-4 py-2.5 text-right">Rekomendasi PO</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="projections.length === 0">
                <td colspan="7" class="px-4 py-5 text-center text-slate-500">
                  Belum ada data stok atau konsumsi pakan.
                </td>
              </tr>
              <tr v-for="item in projections" :key="`${item.warehouse_id}-${item.feed_product_id}`">
                <td class="px-4 py-2.5">
                  <div class="font-medium text-white">{{ item.product_name }}</div>
                  <div class="text-[11px] text-slate-400">{{ item.warehouse_name }} ({{ item.product_sku }})</div>
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ formatDecimal(item.projection.value.available_kg, 2) }} kg
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ formatDecimal(item.projection.value.effective_daily_need_kg, 2) }} kg
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ formatDecimal(item.projection.value.projected_7d_need_kg, 2) }} kg
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ item.projection.value.days_of_supply ? `${formatDecimal(item.projection.value.days_of_supply, 1)} hr` : "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ formatDecimal(item.projection.value.reorder_point_kg, 2) }} kg
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  <span
                    v-if="item.projection.value.reorder_recommended"
                    class="rounded-full bg-amber-950/70 border border-amber-700/60 px-2.5 py-0.5 text-[11px] font-semibold text-amber-300"
                  >
                    Order {{ formatDecimal(item.projection.value.recommended_order_kg, 2) }} kg
                  </span>
                  <span v-else class="text-emerald-400 font-medium">Aman</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Farm, Enclosure & Batch Comparisons -->
      <div v-if="comparisons" class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h2 class="text-sm font-semibold text-white">Perbandingan Lintas Farm</h2>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2">Farm</th>
                  <th class="px-4 py-2 text-right">Batch Aktif</th>
                  <th class="px-4 py-2 text-right">Populasi</th>
                  <th class="px-4 py-2 text-right">Biomassa</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-for="f in comparisons.by_farm" :key="f.farm_id">
                  <td class="px-4 py-2 font-medium text-white">{{ f.farm_name }}</td>
                  <td class="px-4 py-2 text-right tabular-nums">{{ formatInteger(f.active_batches) }}</td>
                  <td class="px-4 py-2 text-right tabular-nums">{{ formatInteger(f.active_population) }} ekor</td>
                  <td class="px-4 py-2 text-right tabular-nums text-emerald-300">
                    {{ formatDecimal(f.total_estimated_biomass_kg, 2) }} kg
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
          <div class="border-b border-slate-800 px-5 py-3">
            <h2 class="text-sm font-semibold text-white">Perbandingan Lintas Kandang / Kolam</h2>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2">Unit</th>
                  <th class="px-4 py-2 text-right">Kapasitas</th>
                  <th class="px-4 py-2 text-right">Populasi</th>
                  <th class="px-4 py-2 text-right">Biomassa</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-for="u in comparisons.by_enclosure" :key="u.unit_id">
                  <td class="px-4 py-2 font-medium text-white">{{ u.enclosure_name }}</td>
                  <td class="px-4 py-2 text-right tabular-nums text-slate-400">
                    {{ u.capacity_value ? `${formatDecimal(u.capacity_value, 1)} ${u.capacity_unit ?? ''}` : "—" }}
                  </td>
                  <td class="px-4 py-2 text-right tabular-nums">{{ formatInteger(u.active_population) }}</td>
                  <td class="px-4 py-2 text-right tabular-nums text-emerald-300">
                    {{ formatDecimal(u.total_estimated_biomass_kg, 2) }} kg
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <section
        v-if="comparisons"
        class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60"
      >
        <div class="border-b border-slate-800 px-5 py-3">
          <h2 class="text-sm font-semibold text-white">Benchmark Siklus / Batch ({{ comparisons.batches.length }})</h2>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Batch</th>
                <th class="px-4 py-2.5">Lokasi</th>
                <th class="px-4 py-2.5 text-right">Populasi</th>
                <th class="px-4 py-2.5 text-right">Biomassa</th>
                <th class="px-4 py-2.5 text-right">SR%</th>
                <th class="px-4 py-2.5 text-right">FCR Ekon</th>
                <th class="px-4 py-2.5 text-right">HPP / kg</th>
                <th class="px-4 py-2.5 text-right">Laba Bersih</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-for="b in comparisons.batches" :key="b.batch_id">
                <td class="px-4 py-2.5 font-medium">
                  <RouterLink
                    :to="`/batches/${b.batch_id}`"
                    class="text-emerald-300 hover:underline"
                  >
                    {{ b.batch_code }}
                  </RouterLink>
                  <div class="text-[11px] text-slate-500">{{ b.status }}</div>
                </td>
                <td class="px-4 py-2.5 text-slate-400">
                  {{ b.farm_name ?? "—" }} · {{ b.enclosure_name ?? "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">{{ formatInteger(b.current_population) }}</td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ b.estimated_biomass_kg ? `${formatDecimal(b.estimated_biomass_kg, 2)} kg` : "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ b.survival_rate_percent ? `${formatDecimal(b.survival_rate_percent, 1)}%` : "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ b.economic_fcr ? formatDecimal(b.economic_fcr, 3) : "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums">
                  {{ b.hpp_per_kg_live ? formatCurrency(b.hpp_per_kg_live, currency) : "—" }}
                </td>
                <td class="px-4 py-2.5 text-right tabular-nums font-semibold">
                  {{ b.net_profit ? formatCurrency(b.net_profit, currency) : "—" }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Calculation Runs Audit -->
      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-5 py-3">
          <h2 class="text-sm font-semibold text-white">
            Riwayat Snapshot Kalkulasi Berversi ({{ calculationRuns.length }})
          </h2>
          <div class="flex items-center gap-2 text-xs">
            <select
              v-model="runFilter.calculation_type"
              class="rounded border border-slate-700 bg-slate-950 px-2.5 py-1 text-slate-200"
              @change="refreshCalculationRuns"
            >
              <option value="">Semua Tipe Rumus</option>
              <option value="biomass">biomass</option>
              <option value="fcr">fcr</option>
              <option value="ration_requirement">ration_requirement</option>
              <option value="feeding_variance">feeding_variance</option>
              <option value="daily_mortality_rate">daily_mortality_rate</option>
              <option value="escalation_status">escalation_status</option>
              <option value="hpp">hpp</option>
              <option value="break_even_price">break_even_price</option>
              <option value="harvest_forecast">harvest_forecast</option>
              <option value="capacity">capacity</option>
            </select>
          </div>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2">Waktu</th>
                <th class="px-4 py-2">Tipe</th>
                <th class="px-4 py-2">Formula / Parameter</th>
                <th class="px-4 py-2">Nilai Snapshot</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="calculationRuns.length === 0">
                <td colspan="4" class="px-4 py-4 text-center text-slate-500">
                  Belum ada calculation runs tersimpan.
                </td>
              </tr>
              <tr v-for="run in calculationRuns" :key="run.id">
                <td class="px-4 py-2 whitespace-nowrap text-slate-400">
                  {{ formatDateTime(run.calculated_at) }}
                </td>
                <td class="px-4 py-2 font-medium text-emerald-300">{{ run.calculation_type }}</td>
                <td class="px-4 py-2 text-slate-400">
                  {{ run.formula_code }}@v{{ run.formula_version }}
                  <span v-if="run.parameter_version">· param v{{ run.parameter_version }}</span>
                </td>
                <td class="px-4 py-2 font-mono text-[11px] text-slate-300 max-w-md truncate">
                  {{ JSON.stringify(run.result_snapshot) }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>
  </div>
</template>
