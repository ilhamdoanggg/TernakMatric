<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import { RouterLink, useRoute } from "vue-router";
import AlertBanner from "@/components/AlertBanner.vue";
import AttachmentsPanel from "@/components/AttachmentsPanel.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import BatchGrowthOutputPanel from "@/features/batches/BatchGrowthOutputPanel.vue";
import BatchHealthPanel from "@/features/batches/BatchHealthPanel.vue";
import BatchTagsFinancePanel from "@/features/batches/BatchTagsFinancePanel.vue";
import {
  formatCurrency,
  formatDate,
  formatDateTime,
  formatDecimal,
  formatInteger,
  toIsoUtcOrNow,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  BatchAnalyticsResponse,
  BatchDetailDto,
  BatchFinancialSummaryResponse,
  BatchHarvestForecastResponse,
  BatchTraceabilityCardDto,
  CalculationResultFcrSummary,
  FcrMode,
  FeedingVarianceDto,
  GrowthSampleDto,
  HealthRecordDto,
  IndividualTagDto,
  MortalityRecordDto,
  ProductionOutputDto,
  RationPlanResponse,
  UiToast,
  VaccinationScheduleDto,
} from "@/types/operations";

const route = useRoute();
const auth = useAuthStore();
const operations = useOperationsStore();

const batchId = computed(() => String(route.params.id ?? ""));
const activeTab = ref<"growth" | "health" | "tags_finance" | "analytics_trace">("growth");
const fcrMode = ref<FcrMode>("economic");

const loading = ref(false);
const toast = ref<UiToast | null>(null);

const detail = ref<BatchDetailDto | null>(null);
const growthSamples = ref<GrowthSampleDto[]>([]);
const outputs = ref<ProductionOutputDto[]>([]);
const vaccinations = ref<VaccinationScheduleDto[]>([]);
const healthRecords = ref<HealthRecordDto[]>([]);
const mortalities = ref<MortalityRecordDto[]>([]);
const tags = ref<IndividualTagDto[]>([]);
const fcrSummary = ref<CalculationResultFcrSummary | null>(null);
const financialSummary = ref<BatchFinancialSummaryResponse | null>(null);
const forecastResult = ref<BatchHarvestForecastResponse | null>(null);
const batchAnalytics = ref<BatchAnalyticsResponse | null>(null);
const rationPlan = ref<RationPlanResponse | null>(null);
const feedingVariance = ref<FeedingVarianceDto | null>(null);
const traceabilityCard = ref<BatchTraceabilityCardDto | null>(null);
const currency = computed(() => auth.activeOrganization.value?.default_currency ?? "IDR");

const canWriteProduction = computed(() => auth.hasPermission("production.write"));
const canWriteHealth = computed(() => auth.hasPermission("health.write"));

const statusForm = reactive({
  status: "active",
  target_end_date: "",
  notes: "",
});
const updatingStatus = ref(false);

const transferForm = reactive({
  to_enclosure_id: "",
  transferred_at: "",
  notes: "",
});
const transferring = ref(false);

const forecastForm = reactive({
  days_until_harvest: 14,
  assumed_survival_rate_percent: "95",
});
const forecasting = ref(false);

const speciesLabel = computed(() => {
  if (!detail.value) return "—";
  const sp = operations.species.value.find((s) => s.id === detail.value?.species_id);
  return sp ? `${sp.common_name}${sp.scientific_name ? ` (${sp.scientific_name})` : ""}` : detail.value.species_id;
});

const enclosureLabel = computed(() => {
  if (!detail.value?.active_enclosure_id) return "Belum ditempatkan";
  const enc = operations.enclosures.value.find(
    (e) => e.id === detail.value?.active_enclosure_id,
  );
  return enc ? `${enc.name} (${enc.code})` : detail.value.active_enclosure_id;
});

async function loadBatchData() {
  if (!auth.hasOrganization.value || !batchId.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    const [
      batchRes,
      samplesRes,
      outputsRes,
      vaxRes,
      healthRes,
      mortalityRes,
      tagsRes,
      fcrRes,
      finRes,
      analyticsRes,
      rationRes,
      varianceRes,
      traceRes,
    ] = await Promise.allSettled([
      operations.services.production.getBatch(batchId.value),
      operations.services.production.listGrowthSamples(batchId.value, { limit: 100 }),
      operations.services.production.listOutputs(batchId.value, { limit: 100 }),
      operations.services.production.listVaccinations(batchId.value),
      operations.services.production.listHealthRecords(batchId.value, { limit: 100 }),
      operations.services.production.listMortalities(batchId.value, { limit: 100 }),
      operations.services.production.listTags(batchId.value),
      operations.services.feeding.getBatchFcr(batchId.value, { mode: fcrMode.value }),
      operations.services.finance.getBatchFinancialSummary(batchId.value),
      operations.services.analytics.getBatchAnalytics(batchId.value),
      operations.services.analytics.computeBatchRationPlan(batchId.value),
      operations.services.feeding.getBatchFeedingVariance(batchId.value),
      operations.services.linkage.getBatchTraceability(batchId.value),
    ]);

    if (batchRes.status === "fulfilled") {
      detail.value = batchRes.value;
      statusForm.status = batchRes.value.status;
      statusForm.target_end_date = batchRes.value.target_end_date ?? "";
      statusForm.notes = batchRes.value.notes ?? "";
      if (!transferForm.to_enclosure_id) {
        const alternative = operations.enclosures.value.find(
          (e) => e.id !== batchRes.value.active_enclosure_id,
        );
        transferForm.to_enclosure_id =
          alternative?.id ?? operations.enclosures.value[0]?.id ?? "";
      }
    } else {
      throw batchRes.reason;
    }

    growthSamples.value = samplesRes.status === "fulfilled" ? samplesRes.value : [];
    outputs.value = outputsRes.status === "fulfilled" ? outputsRes.value : [];
    vaccinations.value = vaxRes.status === "fulfilled" ? vaxRes.value : [];
    healthRecords.value = healthRes.status === "fulfilled" ? healthRes.value : [];
    mortalities.value = mortalityRes.status === "fulfilled" ? mortalityRes.value : [];
    tags.value = tagsRes.status === "fulfilled" ? tagsRes.value : [];
    fcrSummary.value = fcrRes.status === "fulfilled" ? fcrRes.value : null;
    financialSummary.value = finRes.status === "fulfilled" ? finRes.value : null;
    batchAnalytics.value = analyticsRes.status === "fulfilled" ? analyticsRes.value : null;
    rationPlan.value = rationRes.status === "fulfilled" ? rationRes.value : null;
    feedingVariance.value = varianceRes.status === "fulfilled" ? varianceRes.value : null;
    traceabilityCard.value = traceRes.status === "fulfilled" ? traceRes.value : null;
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat detail batch.",
    };
  } finally {
    loading.value = false;
  }
}

async function handleChangeFcrMode(mode: FcrMode) {
  fcrMode.value = mode;
  if (!auth.hasOrganization.value || !batchId.value) return;
  try {
    fcrSummary.value = await operations.services.feeding.getBatchFcr(batchId.value, {
      mode,
    });
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghitung FCR.",
    };
  }
}

async function handleUpdateStatus() {
  updatingStatus.value = true;
  try {
    await operations.services.production.updateBatch(batchId.value, {
      status: statusForm.status,
      target_end_date: statusForm.target_end_date || null,
      notes: statusForm.notes.trim() || null,
    });
    toast.value = { type: "success", message: "Status batch diperbarui." };
    await loadBatchData();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui batch.",
    };
  } finally {
    updatingStatus.value = false;
  }
}

async function handleTransferBatch() {
  if (!transferForm.to_enclosure_id) {
    toast.value = { type: "error", message: "Pilih kandang tujuan terlebih dahulu." };
    return;
  }
  transferring.value = true;
  try {
    await operations.services.production.transferBatch(batchId.value, {
      to_enclosure_id: transferForm.to_enclosure_id,
      transferred_at: toIsoUtcOrNow(transferForm.transferred_at),
      notes: transferForm.notes.trim() || null,
    });
    transferForm.notes = "";
    toast.value = { type: "success", message: "Batch berhasil dipindahkan." };
    await loadBatchData();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memindahkan batch.",
    };
  } finally {
    transferring.value = false;
  }
}

async function handleForecastHarvest() {
  forecasting.value = true;
  try {
    forecastResult.value = await operations.services.production.forecastHarvest(
      batchId.value,
      {
        days_until_harvest: forecastForm.days_until_harvest || null,
        assumed_survival_rate_percent:
          forecastForm.assumed_survival_rate_percent.trim() || null,
      },
    );
    toast.value = { type: "success", message: "Forecast panen selesai dihitung." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghitung forecast panen.",
    };
  } finally {
    forecasting.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value && batchId.value) {
    await loadBatchData();
  }
});

onMounted(() => {
  if (!transferForm.transferred_at) {
    transferForm.transferred_at = new Date().toISOString().slice(0, 16);
  }
  if (auth.hasOrganization.value && batchId.value) {
    void loadBatchData();
  }
});

watch(
  () => [batchId.value, auth.token.value, auth.organizationId.value],
  ([id, tok, org]) => {
    if (id && tok && org) {
      void loadBatchData();
    }
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <div class="flex items-center gap-2 text-xs text-slate-400">
          <RouterLink to="/batches" class="hover:text-emerald-300">← Kembali ke Batch</RouterLink>
          <span>/</span>
          <span class="font-mono text-slate-300">{{ detail?.batch_code ?? batchId.slice(0, 8) }}</span>
        </div>
        <h1 class="mt-2 text-2xl font-bold tracking-tight text-white">
          Batch {{ detail?.batch_code ?? "..." }}
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          {{ speciesLabel }} · {{ enclosureLabel }}
        </p>
      </div>

      <div v-if="detail" class="flex items-center gap-3">
        <span
          v-if="batchAnalytics?.escalation"
          class="rounded-full border px-3 py-1 text-xs font-semibold uppercase"
          :class="
            batchAnalytics.escalation.value.level === 'normal'
              ? 'border-emerald-700/60 bg-emerald-950/60 text-emerald-300'
              : batchAnalytics.escalation.value.level === 'waspada'
                ? 'border-amber-700/60 bg-amber-950/60 text-amber-300'
                : 'border-red-700/70 bg-red-950/70 text-red-300'
          "
        >
          Eskalasi: {{ batchAnalytics.escalation.value.level }}
        </span>
        <span
          class="rounded-full border border-emerald-700/60 bg-emerald-950/60 px-3 py-1 text-xs font-semibold uppercase text-emerald-300"
        >
          {{ detail.status }}
        </span>
        <button
          type="button"
          :disabled="loading"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
          @click="loadBatchData"
        >
          {{ loading ? "Memuat..." : "Muat Ulang" }}
        </button>
      </div>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengelola Detail Batch" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value && detail">
      <!-- Metric Strip -->
      <section class="grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-5">
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="text-xs text-slate-400">Populasi Aktif</div>
          <div class="mt-1 text-2xl font-bold text-white tabular-nums">
            {{ formatInteger(detail.current_population) }}
          </div>
          <div class="mt-1 text-[11px] text-slate-500">
            Awal: {{ formatInteger(detail.initial_count) }} ekor
          </div>
        </div>
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="text-xs text-slate-400">Estimasi Biomassa</div>
          <div class="mt-1 text-2xl font-bold text-emerald-300 tabular-nums">
            {{ detail.estimated_biomass ? `${formatDecimal(detail.estimated_biomass.value, 2)} kg` : "—" }}
          </div>
          <div v-if="detail.estimated_biomass?.assumptions.is_estimate" class="mt-1 text-[11px] text-amber-300">
            Estimasi sampling
          </div>
        </div>
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="text-xs text-slate-400">ABW Terakhir</div>
          <div class="mt-1 text-2xl font-bold text-white tabular-nums">
            {{ detail.latest_abw_g ? `${formatDecimal(detail.latest_abw_g, 2)} g` : "—" }}
          </div>
          <div class="mt-1 text-[11px] text-slate-500">
            {{ formatDateTime(detail.latest_sampled_at) }}
          </div>
        </div>
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="text-xs text-slate-400">ADG / SGR</div>
          <div class="mt-1 text-lg font-bold text-white tabular-nums">
            {{ detail.adg_g_per_day ? `${formatDecimal(detail.adg_g_per_day, 3)} g/hr` : "—" }}
          </div>
          <div class="mt-1 text-[11px] text-slate-400">
            SGR: {{ detail.sgr_percent_per_day ? `${formatDecimal(detail.sgr_percent_per_day, 3)}%` : "—" }}
          </div>
        </div>
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-4">
          <div class="text-xs text-slate-400">Periode</div>
          <div class="mt-1 text-sm font-semibold text-white">
            Mulai {{ formatDate(detail.start_date) }}
          </div>
          <div class="mt-1 text-[11px] text-slate-400">
            Target: {{ formatDate(detail.target_end_date) }}
          </div>
        </div>
      </section>

      <!-- Operational Controls: Update Status, Transfer, Harvest Forecast -->
      <section class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Update Batch -->
        <div v-if="canWriteProduction" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
          <h2 class="text-sm font-semibold text-white">Perbarui Status Batch</h2>
          <form class="mt-3 space-y-3" @submit.prevent="handleUpdateStatus">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Status</label>
                <select
                  v-model="statusForm.status"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                >
                  <option value="planned">planned</option>
                  <option value="active">active</option>
                  <option value="harvesting">harvesting</option>
                  <option value="completed">completed</option>
                  <option value="cancelled">cancelled</option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Target Selesai</label>
                <input
                  v-model="statusForm.target_end_date"
                  type="date"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Catatan</label>
              <input
                v-model="statusForm.notes"
                type="text"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="updatingStatus"
              class="w-full rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-100 hover:bg-slate-700"
            >
              {{ updatingStatus ? "Menyimpan..." : "Simpan Status" }}
            </button>
          </form>
        </div>

        <!-- Transfer Kandang -->
        <div v-if="canWriteProduction" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
          <h2 class="text-sm font-semibold text-white">Transfer Kandang / Kolam</h2>
          <form class="mt-3 space-y-3" @submit.prevent="handleTransferBatch">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Kandang Tujuan *</label>
              <select
                v-model="transferForm.to_enclosure_id"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih kandang...</option>
                <option
                  v-for="enc in operations.enclosures.value"
                  :key="enc.id"
                  :value="enc.id"
                >
                  {{ enc.name }} ({{ enc.code }})
                </option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Catatan Transfer</label>
              <input
                v-model="transferForm.notes"
                type="text"
                placeholder="Grading ke kolam pembesaran"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="transferring"
              class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              {{ transferring ? "Memindahkan..." : "Transfer Batch" }}
            </button>
          </form>
        </div>

        <!-- Harvest Forecast -->
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
          <h2 class="text-sm font-semibold text-white">Simulasi Forecast Panen</h2>
          <form class="mt-3 space-y-3" @submit.prevent="handleForecastHarvest">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Hari ke Panen</label>
                <input
                  v-model.number="forecastForm.days_until_harvest"
                  type="number"
                  min="1"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Asumsi SR (%)</label>
                <input
                  v-model="forecastForm.assumed_survival_rate_percent"
                  type="text"
                  inputmode="decimal"
                  placeholder="95"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <button
              type="submit"
              :disabled="forecasting"
              class="w-full rounded-lg border border-emerald-700 bg-emerald-950/60 px-3 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-900/50"
            >
              {{ forecasting ? "Menghitung..." : "Hitung Forecast Panen" }}
            </button>
          </form>

          <div
            v-if="forecastResult"
            class="mt-3 rounded-lg border border-slate-800 bg-slate-950/60 p-3 text-xs space-y-1"
          >
            <template v-if="forecastResult.meat_forecast">
              <div class="flex justify-between">
                <span class="text-slate-400">Proyeksi ABW:</span>
                <span class="font-semibold text-emerald-300">
                  {{ formatDecimal(forecastResult.meat_forecast.value.projected_abw_g, 2) }} g
                </span>
              </div>
              <div class="flex justify-between">
                <span class="text-slate-400">Proyeksi Panen:</span>
                <span class="font-semibold text-white">
                  {{ formatDecimal(forecastResult.meat_forecast.value.projected_harvest_kg, 2) }} kg
                </span>
              </div>
              <div class="flex justify-between">
                <span class="text-slate-400">Proyeksi Populasi:</span>
                <span class="text-slate-200">
                  {{ formatInteger(forecastResult.meat_forecast.value.projected_population) }} ekor
                </span>
              </div>
              <div class="text-[11px] text-slate-500">
                {{ forecastResult.meat_forecast.formula_code }}@v{{ forecastResult.meat_forecast.formula_version }}
              </div>
            </template>
            <div v-if="forecastResult.egg_forecast" class="flex justify-between">
              <span class="text-slate-400">Proyeksi Telur:</span>
              <span class="font-semibold text-emerald-300">
                {{ formatDecimal(forecastResult.egg_forecast.value, 1) }} {{ forecastResult.egg_forecast.unit }}
              </span>
            </div>
            <div v-if="forecastResult.milk_forecast" class="flex justify-between">
              <span class="text-slate-400">Proyeksi Susu:</span>
              <span class="font-semibold text-emerald-300">
                {{ formatDecimal(forecastResult.milk_forecast.value, 1) }} {{ forecastResult.milk_forecast.unit }}
              </span>
            </div>
            <div v-if="forecastResult.harvest_confidence" class="flex justify-between">
              <span class="text-slate-400">Rentang Confidence &amp; Grade:</span>
              <span class="font-semibold text-slate-200">
                {{ formatDecimal(forecastResult.harvest_confidence.harvest_low_kg, 1) }}–{{ formatDecimal(forecastResult.harvest_confidence.harvest_high_kg, 1) }} kg ({{ forecastResult.harvest_confidence.estimated_grade }})
              </span>
            </div>
            <div v-if="forecastResult.harvest_schedule" class="text-[11px] text-amber-300">
              Estimasi Panen: {{ formatDate(forecastResult.harvest_schedule.estimated_harvest_date) }} · Pengingat H-14: {{ formatDate(forecastResult.harvest_schedule.harvest_reminder_date) }}
            </div>
          </div>
        </div>
      </section>

      <!-- Domain Tabs -->
      <div class="flex flex-wrap gap-2 border-b border-slate-800 pb-3">
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold transition-colors"
          :class="
            activeTab === 'growth'
              ? 'bg-emerald-600 text-white'
              : 'bg-slate-900 text-slate-300 hover:bg-slate-800'
          "
          @click="activeTab = 'growth'"
        >
          Sampling, Output &amp; Mutasi
        </button>
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold transition-colors"
          :class="
            activeTab === 'health'
              ? 'bg-emerald-600 text-white'
              : 'bg-slate-900 text-slate-300 hover:bg-slate-800'
          "
          @click="activeTab = 'health'"
        >
          Kesehatan, Vaksin &amp; Mortalitas
        </button>
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold transition-colors"
          :class="
            activeTab === 'tags_finance'
              ? 'bg-emerald-600 text-white'
              : 'bg-slate-900 text-slate-300 hover:bg-slate-800'
          "
          @click="activeTab = 'tags_finance'"
        >
          FCR, Keuangan &amp; Tag Individu
        </button>
        <button
          type="button"
          class="rounded-lg px-4 py-2 text-xs font-semibold transition-colors"
          :class="
            activeTab === 'analytics_trace'
              ? 'bg-emerald-600 text-white'
              : 'bg-slate-900 text-slate-300 hover:bg-slate-800'
          "
          @click="activeTab = 'analytics_trace'"
        >
          Eskalasi, Ransum, Traceability &amp; Lampiran
        </button>
      </div>

      <BatchGrowthOutputPanel
        v-if="activeTab === 'growth'"
        :batch-id="batchId"
        :growth-samples="growthSamples"
        :outputs="outputs"
        :loading="loading"
        :can-write-production="canWriteProduction"
        @updated="loadBatchData"
        @toast="toast = $event"
      />
      <BatchHealthPanel
        v-else-if="activeTab === 'health'"
        :batch-id="batchId"
        :vaccinations="vaccinations"
        :health-records="healthRecords"
        :mortalities="mortalities"
        :loading="loading"
        :can-write-health="canWriteHealth"
        :can-write-production="canWriteProduction"
        @updated="loadBatchData"
        @toast="toast = $event"
      />
      <BatchTagsFinancePanel
        v-else-if="activeTab === 'tags_finance'"
        :batch-id="batchId"
        :tags="tags"
        :fcr-summary="fcrSummary"
        :financial-summary="financialSummary"
        :fcr-mode="fcrMode"
        :loading="loading"
        :can-write-production="canWriteProduction"
        @updated="loadBatchData"
        @change-fcr-mode="handleChangeFcrMode"
        @toast="toast = $event"
      />
      <div v-else class="space-y-6">
        <section
          v-if="batchAnalytics"
          class="grid grid-cols-1 gap-6 lg:grid-cols-2"
        >
          <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3 text-xs">
            <h3 class="text-sm font-semibold text-white">Matriks Eskalasi Risiko &amp; SR/MR</h3>
            <div class="grid grid-cols-3 gap-3">
              <div>
                <div class="text-slate-400">Survival Rate</div>
                <div class="font-bold text-emerald-300 mt-0.5">
                  {{ detail.survival_rate_percent ? `${formatDecimal(detail.survival_rate_percent, 2)}%` : "—" }}
                </div>
              </div>
              <div>
                <div class="text-slate-400">Mortality Rate</div>
                <div class="font-bold text-white mt-0.5">
                  {{ detail.mortality_rate_percent ? `${formatDecimal(detail.mortality_rate_percent, 2)}%` : "—" }}
                </div>
              </div>
              <div>
                <div class="text-slate-400">Daily MR</div>
                <div class="font-bold text-amber-300 mt-0.5">
                  {{ batchAnalytics.daily_mortality_rate ? `${formatDecimal(batchAnalytics.daily_mortality_rate.value, 2)}%` : "—" }}
                </div>
              </div>
            </div>
            <div v-if="batchAnalytics.escalation" class="space-y-2 border-t border-slate-800 pt-3">
              <div class="font-semibold text-white">
                Status: <span class="uppercase text-emerald-300">{{ batchAnalytics.escalation.value.level }}</span>
              </div>
              <ul v-if="batchAnalytics.escalation.value.reasons.length" class="list-disc pl-4 text-amber-300 space-y-0.5">
                <li v-for="r in batchAnalytics.escalation.value.reasons" :key="r">{{ r }}</li>
              </ul>
              <ul class="list-disc pl-4 text-slate-300 space-y-0.5">
                <li v-for="a in batchAnalytics.escalation.value.recommended_actions" :key="a">{{ a }}</li>
              </ul>
            </div>
          </div>

          <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3 text-xs">
            <h3 class="text-sm font-semibold text-white">Rekomendasi Ransum &amp; Varians Pakan Harian</h3>
            <div v-if="rationPlan?.ration" class="grid grid-cols-2 gap-3">
              <div>
                <div class="text-slate-400">Kebutuhan Harian</div>
                <div class="text-base font-bold text-emerald-300">
                  {{ formatDecimal(rationPlan.ration.value.daily_feed_kg, 2) }} kg/hr
                </div>
              </div>
              <div>
                <div class="text-slate-400">Kebutuhan 7 Hari ({{ rationPlan.ration.value.growth_stage_name ?? "Tahap" }})</div>
                <div class="text-base font-bold text-white">
                  {{ formatDecimal(rationPlan.ration.value.projected_7d_feed_kg, 2) }} kg
                </div>
              </div>
            </div>
            <p v-else class="text-slate-500">
              Tambahkan feeding guidelines pada profil spesies untuk menghitung ransum otomatis.
            </p>
            <div v-if="feedingVariance" class="border-t border-slate-800 pt-3 flex items-center justify-between">
              <span class="text-slate-400">
                Realisasi Hari Ini: {{ formatDecimal(feedingVariance.actual_daily_feed_kg, 2) }} kg / Target {{ formatDecimal(feedingVariance.recommended_daily_feed_kg, 2) }} kg
              </span>
              <span class="font-semibold text-amber-300">
                Varians {{ formatDecimal(feedingVariance.variance.value, 1) }}%
              </span>
            </div>
          </div>
        </section>

        <section
          v-if="traceabilityCard"
          class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-3 text-xs"
        >
          <h3 class="text-sm font-semibold text-white">Kartu Traceability Siklus</h3>
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <div>
              <div class="text-slate-400">Asal Bibit</div>
              <div class="font-medium text-white mt-0.5">
                {{ traceabilityCard.origin_source ?? "Internal" }} ({{ traceabilityCard.origin_batch_code ?? "-" }})
              </div>
            </div>
            <div>
              <div class="text-slate-400">FCR / HPP Terakhir</div>
              <div class="font-medium text-emerald-300 mt-0.5">
                FCR {{ traceabilityCard.latest_fcr ?? "—" }} · {{ traceabilityCard.latest_hpp_per_kg ? formatCurrency(traceabilityCard.latest_hpp_per_kg, currency) : "—" }}
              </div>
            </div>
            <div>
              <div class="text-slate-400">Catatan Operasional</div>
              <div class="font-medium text-white mt-0.5">
                {{ formatInteger(traceabilityCard.total_feed_events) }} pakan · {{ formatInteger(traceabilityCard.completed_vaccinations) }} vaksin · {{ formatInteger(traceabilityCard.health_events) }} catatan kesehatan
              </div>
            </div>
            <div>
              <div class="text-slate-400">Listing / Offtake Selesai</div>
              <div class="font-medium text-white mt-0.5">
                {{ formatInteger(traceabilityCard.harvest_listings.length) }} listing · {{ formatInteger(traceabilityCard.fulfilled_offers.length) }} offtake selesai
              </div>
            </div>
          </div>
        </section>

        <AttachmentsPanel
          entity-type="batches"
          :entity-id="batchId"
          :can-write="canWriteProduction"
          title="Lampiran Dokumentasi Batch (Foto, Sertifikat Benih, Uji Lab)"
          @toast="toast = $event"
        />
      </div>
    </template>
  </div>
</template>
