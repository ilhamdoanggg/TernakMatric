<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { RouterLink } from "vue-router";
import {
  formatCurrency,
  formatDate,
  formatDateTime,
  formatDecimal,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  BatchFinancialSummaryResponse,
  CalculationResultFcrSummary,
  FcrMode,
  IndividualTagDto,
  UiToast,
} from "@/types/operations";

const props = defineProps<{
  batchId: string;
  tags: IndividualTagDto[];
  fcrSummary: CalculationResultFcrSummary | null;
  financialSummary: BatchFinancialSummaryResponse | null;
  fcrMode: FcrMode;
  loading: boolean;
  canWriteProduction: boolean;
}>();

const emit = defineEmits<{
  (e: "updated"): void;
  (e: "change-fcr-mode", mode: FcrMode): void;
  (e: "toast", toast: UiToast): void;
}>();

const auth = useAuthStore();
const operations = useOperationsStore();
const submittingTag = ref(false);

const currency = computed(
  () => auth.activeOrganization.value?.default_currency ?? "IDR",
);

const tagForm = reactive({
  tag_code: "",
  tag_type: "ear_tag",
  sex: "unknown",
  birth_date: "",
  initial_weight_g: "",
  notes: "",
});

async function handleRegisterTag() {
  if (!tagForm.tag_code.trim()) {
    emit("toast", { type: "error", message: "Kode tag wajib diisi." });
    return;
  }
  submittingTag.value = true;
  try {
    await operations.services.production.registerTag(props.batchId, {
      tag_code: tagForm.tag_code.trim(),
      tag_type: tagForm.tag_type,
      sex: tagForm.sex || null,
      birth_date: tagForm.birth_date || null,
      initial_weight_g: tagForm.initial_weight_g.trim() || null,
      notes: tagForm.notes.trim() || null,
    });
    tagForm.tag_code = "";
    tagForm.initial_weight_g = "";
    tagForm.notes = "";
    emit("toast", { type: "success", message: "Tag individu berhasil didaftarkan." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mendaftarkan tag.",
    });
  } finally {
    submittingTag.value = false;
  }
}

async function handleChangeTagStatus(tagId: string, status: string) {
  try {
    await operations.services.production.updateTag(props.batchId, tagId, {
      status,
    });
    emit("toast", { type: "success", message: `Status tag diubah ke ${status}.` });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui status tag.",
    });
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- FCR & Financial Analytics -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <div class="flex items-center justify-between gap-3">
          <div>
            <h3 class="text-sm font-semibold text-white">Analitik FCR (Calculation Engine)</h3>
            <p class="mt-0.5 text-xs text-slate-400">
              Dihitung di backend dengan formula berversi.
            </p>
          </div>
          <select
            :value="fcrMode"
            aria-label="Mode FCR"
            class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            @change="
              emit(
                'change-fcr-mode',
                ($event.target as HTMLSelectElement).value as FcrMode,
              )
            "
          >
            <option value="economic">Economic FCR</option>
            <option value="biological">Biological FCR</option>
          </select>
        </div>

        <div v-if="fcrSummary" class="mt-4 space-y-3 text-xs">
          <div class="grid grid-cols-3 gap-3">
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Nilai FCR</div>
              <div class="mt-1 text-xl font-bold text-emerald-300 tabular-nums">
                {{ formatDecimal(fcrSummary.value.fcr, 3) }}
              </div>
            </div>
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Total Pakan</div>
              <div class="mt-1 text-lg font-semibold text-white tabular-nums">
                {{ formatDecimal(fcrSummary.value.feed_consumed_kg, 3) }} kg
              </div>
            </div>
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Pertambahan Biomassa</div>
              <div class="mt-1 text-lg font-semibold text-white tabular-nums">
                {{ formatDecimal(fcrSummary.value.biomass_gain_kg, 3) }} kg
              </div>
            </div>
          </div>
          <div class="rounded-lg border border-slate-800 bg-slate-950/50 p-3 text-slate-400 space-y-1">
            <div>
              Formula: <code class="text-slate-200">{{ fcrSummary.formula_code }}@v{{ fcrSummary.formula_version }}</code>
              · Param: v{{ fcrSummary.parameter_version }}
            </div>
            <div>Dihitung: {{ formatDateTime(fcrSummary.calculated_at) }}</div>
            <div v-if="fcrSummary.assumptions.is_estimate" class="text-amber-300">
              Estimasi: {{ fcrSummary.assumptions.notes.join("; ") || "Berdasarkan sampling & asumsi populasi." }}
            </div>
          </div>
        </div>
        <p v-else class="mt-4 text-xs text-slate-500">
          {{ loading ? "Menghitung FCR..." : "Belum cukup data pakan atau biomassa untuk menghitung FCR." }}
        </p>
      </section>

      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <div class="flex items-center justify-between gap-3">
          <div>
            <h3 class="text-sm font-semibold text-white">Ringkasan Keuangan &amp; HPP Batch</h3>
            <p class="mt-0.5 text-xs text-slate-400">Biaya operasional, pendapatan, dan laba bersih.</p>
          </div>
          <RouterLink
            to="/finance"
            class="text-xs font-medium text-emerald-400 hover:text-emerald-300"
          >
            Buka Keuangan →
          </RouterLink>
        </div>

        <div v-if="financialSummary" class="mt-4 space-y-3 text-xs">
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Total Biaya</div>
              <div class="mt-1 font-semibold text-white tabular-nums">
                {{ formatCurrency(financialSummary.pnl.value.total_cost, currency) }}
              </div>
            </div>
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Pendapatan</div>
              <div class="mt-1 font-semibold text-emerald-300 tabular-nums">
                {{ formatCurrency(financialSummary.pnl.value.total_revenue, currency) }}
              </div>
            </div>
            <div class="rounded-lg border border-slate-800 bg-slate-950/60 p-3">
              <div class="text-slate-400">Laba Bersih</div>
              <div class="mt-1 font-semibold text-white tabular-nums">
                {{ formatCurrency(financialSummary.pnl.value.net_profit, currency) }}
              </div>
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div class="rounded-lg border border-slate-800 bg-slate-950/50 p-3">
              <div class="text-slate-400">HPP / kg Hidup</div>
              <div class="mt-1 font-semibold text-slate-100 tabular-nums">
                {{
                  financialSummary.hpp_per_kg_live
                    ? formatCurrency(financialSummary.hpp_per_kg_live.value, currency)
                    : "—"
                }}
              </div>
            </div>
            <div class="rounded-lg border border-slate-800 bg-slate-950/50 p-3">
              <div class="text-slate-400">Biaya Pakan &amp; Ops</div>
              <div class="mt-1 font-semibold text-slate-100 tabular-nums">
                {{ formatCurrency(financialSummary.costs.feed_cost, currency) }} ·
                {{ formatCurrency(financialSummary.costs.operational_cost, currency) }}
              </div>
            </div>
          </div>
        </div>
        <p v-else class="mt-4 text-xs text-slate-500">
          {{ loading ? "Memuat ringkasan keuangan..." : "Belum ada data keuangan untuk batch ini." }}
        </p>
      </section>
    </div>

    <!-- Individual Tags -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
      <section v-if="canWriteProduction" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Daftar Tag Individu</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRegisterTag">
          <div>
            <label class="mb-1 block text-xs text-slate-400">Kode Tag *</label>
            <input
              v-model="tagForm.tag_code"
              type="text"
              required
              placeholder="TAG-001"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Tipe Tag</label>
              <select
                v-model="tagForm.tag_type"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="ear_tag">Ear Tag</option>
                <option value="rfid">RFID</option>
                <option value="leg_band">Leg Band</option>
                <option value="microchip">Microchip</option>
                <option value="tattoo">Tattoo</option>
                <option value="other">Lainnya</option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Kelamin</label>
              <select
                v-model="tagForm.sex"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="unknown">Tidak Diketahui</option>
                <option value="male">Jantan</option>
                <option value="female">Betina</option>
              </select>
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Tanggal Lahir</label>
              <input
                v-model="tagForm.birth_date"
                type="date"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Bobot Awal (g)</label>
              <input
                v-model="tagForm.initial_weight_g"
                type="text"
                inputmode="decimal"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <button
            type="submit"
            :disabled="submittingTag"
            class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {{ submittingTag ? "Menyimpan..." : "Daftarkan Tag" }}
          </button>
        </form>
      </section>

      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60 lg:col-span-2">
        <div class="border-b border-slate-800 px-5 py-3">
          <h3 class="text-sm font-semibold text-white">Daftar Identitas Individu ({{ tags.length }})</h3>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Kode Tag</th>
                <th class="px-4 py-2.5">Tipe</th>
                <th class="px-4 py-2.5">Kelamin</th>
                <th class="px-4 py-2.5">Tgl Lahir</th>
                <th class="px-4 py-2.5">Status</th>
                <th class="px-4 py-2.5 text-right">Ubah Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="tags.length === 0">
                <td colspan="6" class="px-4 py-6 text-center text-slate-500">Belum ada tag individu terdaftar.</td>
              </tr>
              <tr v-for="tag in tags" :key="tag.id">
                <td class="px-4 py-2.5 font-mono font-medium text-white">{{ tag.tag_code }}</td>
                <td class="px-4 py-2.5">{{ tag.tag_type }}</td>
                <td class="px-4 py-2.5">{{ tag.sex ?? "—" }}</td>
                <td class="px-4 py-2.5">{{ formatDate(tag.birth_date) }}</td>
                <td class="px-4 py-2.5 uppercase">{{ tag.status }}</td>
                <td class="px-4 py-2.5 text-right">
                  <select
                    v-if="canWriteProduction"
                    :value="tag.status"
                    aria-label="Status tag"
                    class="rounded border border-slate-700 bg-slate-950 px-2 py-1 text-[11px] text-slate-200"
                    @change="
                      handleChangeTagStatus(
                        tag.id,
                        ($event.target as HTMLSelectElement).value,
                      )
                    "
                  >
                    <option value="active">active</option>
                    <option value="culled">culled</option>
                    <option value="deceased">deceased</option>
                    <option value="sold">sold</option>
                    <option value="transferred">transferred</option>
                  </select>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>
