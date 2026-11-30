<script setup lang="ts">
import { RouterLink } from "vue-router";
import {
  formatCurrency,
  formatDecimal,
  formatInteger,
  speciesCategoryLabel,
} from "@/lib/format";
import type { DashboardBatchRow } from "@/types/dashboard";

withDefaults(
  defineProps<{
    rows: DashboardBatchRow[];
    loading?: boolean;
    currency?: string;
  }>(),
  {
    loading: false,
    currency: "IDR",
  },
);

function growthSummary(row: DashboardBatchRow): string {
  const parts: string[] = [];
  if (row.batch.adg_g_per_day) {
    parts.push(`ADG ${formatDecimal(row.batch.adg_g_per_day, 2)} g/hr`);
  }
  if (row.batch.sgr_percent_per_day) {
    parts.push(`SGR ${formatDecimal(row.batch.sgr_percent_per_day, 2)}%/hr`);
  }
  if (parts.length === 0 && row.batch.latest_abw_g) {
    parts.push(`ABW ${formatDecimal(row.batch.latest_abw_g, 2)} g`);
  }
  return parts.length > 0 ? parts.join(" · ") : "Belum ada sampling";
}

function statusBadgeClass(status: string): string {
  switch (status) {
    case "active":
      return "border-emerald-800/60 bg-emerald-950/70 text-emerald-300";
    case "harvesting":
      return "border-sky-800/60 bg-sky-950/70 text-sky-300";
    case "planned":
      return "border-amber-800/60 bg-amber-950/70 text-amber-300";
    case "completed":
      return "border-slate-700 bg-slate-800 text-slate-300";
    default:
      return "border-red-800/60 bg-red-950/70 text-red-300";
  }
}
</script>

<template>
  <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/70">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-5 py-4">
      <div>
        <h2 class="text-base font-semibold text-white">
          Cohort / Batch Lintas Spesies (Data Live)
        </h2>
        <p class="text-xs text-slate-400">
          Klik kode batch untuk membuka detail populasi, sampling, pakan, kesehatan, dan keuangan.
        </p>
      </div>
      <span class="rounded-full bg-slate-800 px-3 py-1 text-xs font-medium text-emerald-300">
        {{ formatInteger(rows.length) }} batch
      </span>
    </div>

    <div class="overflow-x-auto">
      <table class="w-full text-left text-sm">
        <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
          <tr>
            <th scope="col" class="px-5 py-3">Batch</th>
            <th scope="col" class="px-5 py-3">Spesies</th>
            <th scope="col" class="px-5 py-3">Enclosure</th>
            <th scope="col" class="px-5 py-3">Status</th>
            <th scope="col" class="px-5 py-3 text-right">Populasi</th>
            <th scope="col" class="px-5 py-3 text-right">Biomassa (Est.)</th>
            <th scope="col" class="px-5 py-3">Pertumbuhan</th>
            <th scope="col" class="px-5 py-3 text-right">FCR</th>
            <th scope="col" class="px-5 py-3 text-right">HPP / kg</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-slate-800/70">
          <tr v-if="loading && rows.length === 0">
            <td colspan="9" class="px-5 py-10 text-center text-sm text-slate-400">
              Memuat ringkasan batch dari server...
            </td>
          </tr>
          <tr v-else-if="rows.length === 0">
            <td colspan="9" class="px-5 py-10 text-center text-sm text-slate-400">
              Belum ada batch produksi pada organisasi ini.
              <RouterLink
                to="/batches"
                class="ml-1 font-semibold text-emerald-400 hover:underline"
              >
                Buat batch pertama &rarr;
              </RouterLink>
            </td>
          </tr>
          <tr
            v-for="row in rows"
            :key="row.batch.id"
            class="hover:bg-slate-800/40 transition-colors"
          >
            <td class="px-5 py-3 font-mono">
              <RouterLink
                :to="`/batches/${row.batch.id}`"
                class="font-semibold text-emerald-300 hover:text-emerald-200 hover:underline"
              >
                {{ row.batch.batch_code }}
              </RouterLink>
            </td>
            <td class="px-5 py-3">
              <div class="font-medium text-white">{{ row.speciesName }}</div>
              <div class="text-xs text-slate-400">
                {{ speciesCategoryLabel(row.speciesCategory) }}
              </div>
            </td>
            <td class="px-5 py-3 text-slate-300">{{ row.enclosureName }}</td>
            <td class="px-5 py-3">
              <span
                class="rounded border px-2 py-0.5 text-[11px] font-semibold uppercase"
                :class="statusBadgeClass(row.batch.status)"
              >
                {{ row.batch.status }}
              </span>
            </td>
            <td class="px-5 py-3 text-right font-mono text-slate-200">
              {{ formatInteger(row.batch.current_population) }}
            </td>
            <td class="px-5 py-3 text-right font-mono text-slate-200">
              {{
                row.batch.estimated_biomass?.value
                  ? `${formatDecimal(row.batch.estimated_biomass.value, 2)} kg`
                  : "—"
              }}
            </td>
            <td class="px-5 py-3 text-xs text-slate-300">
              {{ growthSummary(row) }}
            </td>
            <td class="px-5 py-3 text-right font-mono text-slate-200">
              {{ row.fcr?.value.fcr ? formatDecimal(row.fcr.value.fcr, 3) : "—" }}
            </td>
            <td class="px-5 py-3 text-right font-mono font-medium text-white">
              {{
                row.financialSummary?.hpp_per_kg_live?.value
                  ? formatCurrency(
                      row.financialSummary.hpp_per_kg_live.value,
                      currency,
                    )
                  : "—"
              }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
