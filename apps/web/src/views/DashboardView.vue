<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, watch } from "vue";
import { RouterLink } from "vue-router";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import MetricCard from "@/components/MetricCard.vue";
import SpeciesOverviewTable from "@/features/dashboard/SpeciesOverviewTable.vue";
import { formatDecimal, formatInteger } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";

const auth = useAuthStore();
const operations = useOperationsStore();

const activeCurrency = computed(
  () => auth.activeOrganization.value?.default_currency ?? "IDR",
);

const biomassCardValue = computed(() =>
  operations.totalEstimatedBiomassKg.value
    ? `${formatDecimal(operations.totalEstimatedBiomassKg.value, 2)} kg`
    : "—",
);

const inventoryCardValue = computed(() =>
  operations.totalInventoryKg.value
    ? `${formatDecimal(operations.totalInventoryKg.value, 2)} kg`
    : "0 kg",
);

async function loadData() {
  await operations.refreshDashboard();
}

onServerPrefetch(loadData);

onMounted(() => {
  if (operations.batchSummaries.value.length === 0 || !operations.apiHealth.value) {
    void loadData();
  }
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) {
      void loadData();
    }
  },
);
</script>

<template>
  <main class="space-y-8">
    <header class="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
      <div>
        <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
          TernakMatric · Multi-Species SaaS
        </p>
        <h1 class="text-3xl font-bold tracking-tight text-white">
          Dashboard Produksi &amp; Analitik
        </h1>
        <p class="mt-1 text-xs text-slate-400">
          Data live dari API backend &middot; Calculation Engine v1 (FCR &middot; ADG &middot; SGR &middot; HPP)
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <button
          v-if="auth.hasOrganization.value"
          type="button"
          :disabled="operations.loadingDashboard.value"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50 transition-colors"
          @click="loadData"
        >
          {{ operations.loadingDashboard.value ? "Memuat..." : "Segarkan Data" }}
        </button>
        <RouterLink
          to="/batches"
          class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 transition-colors"
        >
          Kelola Batch &rarr;
        </RouterLink>
      </div>
    </header>

    <AlertBanner
      :toast="
        operations.dashboardError.value
          ? { type: 'error', message: operations.dashboardError.value }
          : null
      "
      @dismiss="operations.dashboardError.value = null"
    />

    <AuthRequiredBanner />

    <template v-if="auth.hasOrganization.value">
      <section class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <MetricCard
          label="Populasi Hidup Aktif"
          :value="`${formatInteger(operations.totalAlivePopulation.value)} ekor`"
          :hint="`${formatInteger(operations.activeBatches.value.length)} cohort aktif di ${formatInteger(operations.enclosures.value.length)} enclosure`"
        />
        <MetricCard
          label="Estimasi Biomassa Aktif"
          :value="biomassCardValue"
          hint="Agregasi estimasi backend berbasis sampling terakhir"
        />
        <MetricCard
          label="Stok Pakan di Gudang"
          :value="inventoryCardValue"
          :hint="`${formatInteger(operations.warehouses.value.length)} gudang · ${formatInteger(operations.inventoryBalances.value.length)} lot SKU`"
        />
        <MetricCard
          label="Jadwal Vaksinasi"
          :value="`${formatInteger(operations.dueVaccinationsCount.value)} Jadwal`"
          :hint="`${formatInteger(operations.overdueVaccinationsCount.value)} overdue · ${formatInteger(operations.farms.value.length)} farm`"
        />
      </section>

      <section class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <RouterLink
          to="/batches"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Produksi &amp; Cohort</p>
          <p class="mt-1 text-xs text-slate-400">
            Buat batch baru, transfer unit, sampling ABW/ADG/SGR, dan panen.
          </p>
        </RouterLink>
        <RouterLink
          to="/inventory"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Gudang &amp; Pakan</p>
          <p class="mt-1 text-xs text-slate-400">
            Stok per lot, transaksi gudang, konversi unit, dan catat pakan harian.
          </p>
        </RouterLink>
        <RouterLink
          to="/enclosures"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Kandang &amp; Lingkungan</p>
          <p class="mt-1 text-xs text-slate-400">
            Kalkulator kapasitas multi-batch serta catatan DO, pH, suhu, NH3.
          </p>
        </RouterLink>
        <RouterLink
          to="/analytics"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Analitik &amp; Proyeksi</p>
          <p class="mt-1 text-xs text-slate-400">
            Perbandingan lintas farm/kandang, proyeksi stok 7 hari &amp; harga impas.
          </p>
        </RouterLink>
        <RouterLink
          to="/supply-market"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Rantai Pasok &amp; Pasar</p>
          <p class="mt-1 text-xs text-slate-400">
            PO pemasok input, listing panen, penawaran offtaker &amp; traceability.
          </p>
        </RouterLink>
        <RouterLink
          to="/notifications"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">
            Notifikasi ({{ formatInteger(operations.unreadNotificationsCount.value) }})
          </p>
          <p class="mt-1 text-xs text-slate-400">
            Peringatan WhatsApp/Email/Push/In-App &amp; pusat dokumen organisasi.
          </p>
        </RouterLink>
        <RouterLink
          to="/finance"
          class="rounded-xl border border-slate-800 bg-slate-900/60 p-4 hover:border-emerald-700/60 hover:bg-slate-900 transition-colors"
        >
          <p class="text-xs font-semibold text-emerald-400">Keuangan, Kas &amp; HPP</p>
          <p class="mt-1 text-xs text-slate-400">
            Rekening kas/bank, buku besar, biaya operasional, penjualan &amp; margin.
          </p>
        </RouterLink>
      </section>

      <SpeciesOverviewTable
        :rows="operations.dashboardRows.value"
        :loading="operations.loadingDashboard.value"
        :currency="activeCurrency"
      />
    </template>
  </main>
</template>
