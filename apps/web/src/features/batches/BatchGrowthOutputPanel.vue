<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import {
  formatDateTime,
  formatDecimal,
  formatInteger,
  generateUuid,
  toIsoUtcOrNow,
} from "@/lib/format";
import { useOperationsStore } from "@/stores";
import type {
  GrowthSampleDto,
  MovementType,
  OutputType,
  ProductionOutputDto,
  UiToast,
} from "@/types/operations";

const props = defineProps<{
  batchId: string;
  growthSamples: GrowthSampleDto[];
  outputs: ProductionOutputDto[];
  loading: boolean;
  canWriteProduction: boolean;
}>();

const emit = defineEmits<{
  (e: "updated"): void;
  (e: "toast", toast: UiToast): void;
}>();

const operations = useOperationsStore();
const submittingSample = ref(false);
const submittingOutput = ref(false);
const submittingMovement = ref(false);

const sampleForm = reactive({
  sampled_at: "",
  sample_count: 30,
  total_sample_weight_g: "",
  average_length_cm: "",
  method: "sampling_jaring",
  notes: "",
});

const outputForm = reactive({
  output_type: "harvest" as OutputType,
  quantity: "",
  unit: "kg",
  headcount_removed: "",
  average_weight_g: "",
  grade: "",
  occurred_at: "",
  notes: "",
});

const movementForm = reactive({
  movement_type: "adjustment" as MovementType,
  quantity_delta: 0,
  occurred_at: "",
  reason: "",
});

onMounted(() => {
  const nowSlice = new Date().toISOString().slice(0, 16);
  if (!sampleForm.sampled_at) sampleForm.sampled_at = nowSlice;
  if (!outputForm.occurred_at) outputForm.occurred_at = nowSlice;
  if (!movementForm.occurred_at) movementForm.occurred_at = nowSlice;
});

async function handleRecordSample() {
  if (!sampleForm.total_sample_weight_g.trim() || sampleForm.sample_count <= 0) {
    emit("toast", {
      type: "error",
      message: "Jumlah sampel (> 0) dan bobot total sampel (gram) wajib diisi.",
    });
    return;
  }
  submittingSample.value = true;
  try {
    await operations.services.production.recordGrowthSample(props.batchId, {
      sampled_at: toIsoUtcOrNow(sampleForm.sampled_at),
      sample_count: sampleForm.sample_count,
      total_sample_weight_g: sampleForm.total_sample_weight_g.trim(),
      average_length_cm: sampleForm.average_length_cm.trim() || null,
      method: sampleForm.method.trim() || null,
      notes: sampleForm.notes.trim() || null,
    });
    sampleForm.total_sample_weight_g = "";
    sampleForm.average_length_cm = "";
    sampleForm.notes = "";
    emit("toast", { type: "success", message: "Sampling pertumbuhan berhasil dicatat." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat sampling.",
    });
  } finally {
    submittingSample.value = false;
  }
}

async function handleRecordOutput() {
  if (!outputForm.quantity.trim()) {
    emit("toast", { type: "error", message: "Kuantitas output wajib diisi." });
    return;
  }
  submittingOutput.value = true;
  try {
    await operations.services.production.recordOutput(props.batchId, {
      output_type: outputForm.output_type,
      quantity: outputForm.quantity.trim(),
      unit: outputForm.unit.trim() || "kg",
      headcount_removed: outputForm.headcount_removed
        ? Number.parseInt(outputForm.headcount_removed, 10)
        : null,
      average_weight_g: outputForm.average_weight_g.trim() || null,
      grade: outputForm.grade.trim() || null,
      occurred_at: toIsoUtcOrNow(outputForm.occurred_at),
      notes: outputForm.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    outputForm.quantity = "";
    outputForm.headcount_removed = "";
    outputForm.average_weight_g = "";
    outputForm.grade = "";
    outputForm.notes = "";
    emit("toast", { type: "success", message: "Output produksi berhasil dicatat." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat output.",
    });
  } finally {
    submittingOutput.value = false;
  }
}

async function handleRecordMovement() {
  if (!movementForm.quantity_delta) {
    emit("toast", {
      type: "error",
      message: "Delta jumlah populasi tidak boleh 0.",
    });
    return;
  }
  submittingMovement.value = true;
  try {
    await operations.services.production.recordStockMovement(props.batchId, {
      movement_type: movementForm.movement_type,
      quantity_delta: movementForm.quantity_delta,
      occurred_at: toIsoUtcOrNow(movementForm.occurred_at),
      reason: movementForm.reason.trim() || null,
      idempotency_key: generateUuid(),
    });
    movementForm.quantity_delta = 0;
    movementForm.reason = "";
    emit("toast", { type: "success", message: "Mutasi stok batch tercatat." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat mutasi stok.",
    });
  } finally {
    submittingMovement.value = false;
  }
}
</script>

<template>
  <div class="space-y-6">
    <div v-if="canWriteProduction" class="grid grid-cols-1 gap-6 lg:grid-cols-3">
      <!-- Form Sampling -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Catat Sampling Pertumbuhan</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRecordSample">
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu Sampling</label>
              <input
                v-model="sampleForm.sampled_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Jumlah Sampel (ekor) *</label>
              <input
                v-model.number="sampleForm.sample_count"
                type="number"
                min="1"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Bobot Total Sampel (g) *</label>
              <input
                v-model="sampleForm.total_sample_weight_g"
                type="text"
                inputmode="decimal"
                placeholder="5565"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Panjang Rata2 (cm)</label>
              <input
                v-model="sampleForm.average_length_cm"
                type="text"
                inputmode="decimal"
                placeholder="opsional"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Metode</label>
              <input
                v-model="sampleForm.method"
                type="text"
                placeholder="sampling_jaring"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Catatan</label>
              <input
                v-model="sampleForm.notes"
                type="text"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <p class="text-[11px] text-slate-500">
            ABW (bobot rata-rata), ADG, dan SGR dihitung otomatis oleh backend dari total bobot sampel.
          </p>
          <button
            type="submit"
            :disabled="submittingSample"
            class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {{ submittingSample ? "Menyimpan..." : "Simpan Sampling" }}
          </button>
        </form>
      </section>

      <!-- Form Output -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Catat Panen / Output Produksi</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRecordOutput">
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Tipe Output</label>
              <select
                v-model="outputForm.output_type"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="harvest">Panen (harvest)</option>
                <option value="eggs">Telur (eggs)</option>
                <option value="milk">Susu (milk)</option>
                <option value="culled">Afkir (culled)</option>
                <option value="manure">Pupuk (manure)</option>
                <option value="wool">Wool</option>
                <option value="other">Lainnya</option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu</label>
              <input
                v-model="outputForm.occurred_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Kuantitas *</label>
              <input
                v-model="outputForm.quantity"
                type="text"
                inputmode="decimal"
                placeholder="250.5"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Satuan</label>
              <select
                v-model="outputForm.unit"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="kg">kg</option>
                <option value="g">g</option>
                <option value="head">ekor (head)</option>
                <option value="egg">butir (egg)</option>
                <option value="tray">tray</option>
                <option value="liter">liter</option>
                <option value="crate">crate</option>
                <option value="other">other</option>
              </select>
            </div>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Populasi Terkeluar (ekor)</label>
              <input
                v-model="outputForm.headcount_removed"
                type="number"
                min="0"
                placeholder="opsional"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Grade / Mutu</label>
              <input
                v-model="outputForm.grade"
                type="text"
                placeholder="Grade A"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Catatan</label>
            <input
              v-model="outputForm.notes"
              type="text"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <button
            type="submit"
            :disabled="submittingOutput"
            class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {{ submittingOutput ? "Menyimpan..." : "Catat Output" }}
          </button>
        </form>
      </section>

      <!-- Form Stock Movement -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Ledger Mutasi Stok Populasi</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRecordMovement">
          <div>
            <label class="mb-1 block text-xs text-slate-400">Tipe Mutasi</label>
            <select
              v-model="movementForm.movement_type"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="addition">Penambahan (addition)</option>
              <option value="cull">Afkir (cull)</option>
              <option value="harvest_removal">Pengurangan Panen</option>
              <option value="adjustment">Koreksi / Adjustment</option>
            </select>
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Delta Ekor (+/-) *</label>
              <input
                v-model.number="movementForm.quantity_delta"
                type="number"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu</label>
              <input
                v-model="movementForm.occurred_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Alasan</label>
            <input
              v-model="movementForm.reason"
              type="text"
              placeholder="Audit hitung fisik"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <p class="text-[11px] text-slate-500">
            Ledger bersifat append-only; pengurangan memakai delta negatif (misal -5).
          </p>
          <button
            type="submit"
            :disabled="submittingMovement"
            class="w-full rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-100 hover:bg-slate-700 disabled:opacity-50"
          >
            {{ submittingMovement ? "Memproses..." : "Catat Mutasi" }}
          </button>
        </form>
      </section>
    </div>

    <!-- History tables -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="border-b border-slate-800 px-5 py-3">
          <h3 class="text-sm font-semibold text-white">Riwayat Sampling Pertumbuhan</h3>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Tanggal</th>
                <th class="px-4 py-2.5">Sampel</th>
                <th class="px-4 py-2.5">Total (g)</th>
                <th class="px-4 py-2.5">ABW (g)</th>
                <th class="px-4 py-2.5">Catatan</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="loading && growthSamples.length === 0">
                <td colspan="5" class="px-4 py-6 text-center text-slate-500">Memuat sampling...</td>
              </tr>
              <tr v-else-if="growthSamples.length === 0">
                <td colspan="5" class="px-4 py-6 text-center text-slate-500">Belum ada data sampling.</td>
              </tr>
              <tr v-for="s in growthSamples" :key="s.id">
                <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDateTime(s.sampled_at) }}</td>
                <td class="px-4 py-2.5 tabular-nums">{{ formatInteger(s.sample_count) }}</td>
                <td class="px-4 py-2.5 tabular-nums">{{ formatDecimal(s.total_sample_weight_g, 2) }}</td>
                <td class="px-4 py-2.5 font-semibold text-emerald-300 tabular-nums">
                  {{ formatDecimal(s.average_weight_g, 3) }}
                </td>
                <td class="px-4 py-2.5 text-slate-400">{{ s.notes ?? "—" }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="border-b border-slate-800 px-5 py-3">
          <h3 class="text-sm font-semibold text-white">Riwayat Panen &amp; Output</h3>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Waktu</th>
                <th class="px-4 py-2.5">Tipe</th>
                <th class="px-4 py-2.5">Kuantitas</th>
                <th class="px-4 py-2.5">ABW (g)</th>
                <th class="px-4 py-2.5">Grade</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="loading && outputs.length === 0">
                <td colspan="5" class="px-4 py-6 text-center text-slate-500">Memuat output...</td>
              </tr>
              <tr v-else-if="outputs.length === 0">
                <td colspan="5" class="px-4 py-6 text-center text-slate-500">Belum ada output tercatat.</td>
              </tr>
              <tr v-for="o in outputs" :key="o.id">
                <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDateTime(o.occurred_at) }}</td>
                <td class="px-4 py-2.5 uppercase font-medium">{{ o.output_type }}</td>
                <td class="px-4 py-2.5 font-semibold text-emerald-300 tabular-nums">
                  {{ formatDecimal(o.quantity, 3) }} {{ o.unit }}
                </td>
                <td class="px-4 py-2.5 tabular-nums">
                  {{ o.average_weight_g ? formatDecimal(o.average_weight_g, 2) : "—" }}
                </td>
                <td class="px-4 py-2.5 text-slate-400">{{ o.grade ?? "—" }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>
