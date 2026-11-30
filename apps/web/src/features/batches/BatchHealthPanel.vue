<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import {
  formatDate,
  formatDateTime,
  formatInteger,
  generateUuid,
  todayDateInput,
  toIsoUtcOrNow,
} from "@/lib/format";
import { useOperationsStore } from "@/stores";
import type {
  HealthRecordDto,
  MortalityRecordDto,
  UiToast,
  VaccinationScheduleDto,
} from "@/types/operations";

const props = defineProps<{
  batchId: string;
  vaccinations: VaccinationScheduleDto[];
  healthRecords: HealthRecordDto[];
  mortalities: MortalityRecordDto[];
  loading: boolean;
  canWriteHealth: boolean;
  canWriteProduction: boolean;
}>();

const emit = defineEmits<{
  (e: "updated"): void;
  (e: "toast", toast: UiToast): void;
}>();

const operations = useOperationsStore();
const submittingVax = ref(false);
const submittingHealth = ref(false);
const submittingMortality = ref(false);

const vaxForm = reactive({
  vaccine_name: "",
  target_disease: "",
  scheduled_date: "",
  route: "drinking_water",
  dosage: "",
  notes: "",
});

const healthForm = reactive({
  category: "observation",
  observed_at: "",
  description: "",
  treatment_product: "",
  dosage: "",
  withdrawal_days: "",
});

const mortalityForm = reactive({
  quantity: 1,
  occurred_at: "",
  suspected_cause: "",
  notes: "",
});

onMounted(() => {
  const nowSlice = new Date().toISOString().slice(0, 16);
  if (!vaxForm.scheduled_date) vaxForm.scheduled_date = todayDateInput();
  if (!healthForm.observed_at) healthForm.observed_at = nowSlice;
  if (!mortalityForm.occurred_at) mortalityForm.occurred_at = nowSlice;
});

async function handleScheduleVax() {
  if (!vaxForm.vaccine_name.trim() || !vaxForm.scheduled_date) {
    emit("toast", { type: "error", message: "Nama vaksin dan tanggal wajib diisi." });
    return;
  }
  submittingVax.value = true;
  try {
    await operations.services.production.scheduleVaccination(props.batchId, {
      vaccine_name: vaxForm.vaccine_name.trim(),
      target_disease: vaxForm.target_disease.trim() || null,
      scheduled_date: vaxForm.scheduled_date,
      route: vaxForm.route || "other",
      dosage: vaxForm.dosage.trim() || null,
      notes: vaxForm.notes.trim() || null,
    });
    vaxForm.vaccine_name = "";
    vaxForm.target_disease = "";
    vaxForm.dosage = "";
    vaxForm.notes = "";
    emit("toast", { type: "success", message: "Jadwal vaksinasi ditambahkan." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat jadwal vaksin.",
    });
  } finally {
    submittingVax.value = false;
  }
}

async function handleUpdateVaxStatus(
  vaccinationId: string,
  status: "completed" | "skipped",
) {
  try {
    await operations.services.production.updateVaccinationStatus(vaccinationId, {
      status,
      completed_at: status === "completed" ? new Date().toISOString() : null,
    });
    emit("toast", { type: "success", message: `Status vaksin diubah ke ${status}.` });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui vaksinasi.",
    });
  }
}

async function handleRecordHealth() {
  if (!healthForm.description.trim()) {
    emit("toast", { type: "error", message: "Deskripsi kondisi kesehatan wajib diisi." });
    return;
  }
  submittingHealth.value = true;
  try {
    await operations.services.production.recordHealthEvent(props.batchId, {
      category: healthForm.category,
      observed_at: toIsoUtcOrNow(healthForm.observed_at),
      description: healthForm.description.trim(),
      treatment_product: healthForm.treatment_product.trim() || null,
      dosage: healthForm.dosage.trim() || null,
      withdrawal_days: healthForm.withdrawal_days
        ? Number.parseInt(healthForm.withdrawal_days, 10)
        : null,
    });
    healthForm.description = "";
    healthForm.treatment_product = "";
    healthForm.dosage = "";
    healthForm.withdrawal_days = "";
    emit("toast", { type: "success", message: "Catatan kesehatan tersimpan." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat kesehatan.",
    });
  } finally {
    submittingHealth.value = false;
  }
}

async function handleRecordMortality() {
  if (mortalityForm.quantity <= 0) {
    emit("toast", { type: "error", message: "Jumlah mortalitas harus > 0." });
    return;
  }
  submittingMortality.value = true;
  try {
    await operations.services.production.recordMortality(props.batchId, {
      quantity: mortalityForm.quantity,
      occurred_at: toIsoUtcOrNow(mortalityForm.occurred_at),
      suspected_cause: mortalityForm.suspected_cause.trim() || null,
      notes: mortalityForm.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    mortalityForm.quantity = 1;
    mortalityForm.suspected_cause = "";
    mortalityForm.notes = "";
    emit("toast", { type: "success", message: "Mortalitas tercatat & populasi diperbarui." });
    emit("updated");
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat mortalitas.",
    });
  } finally {
    submittingMortality.value = false;
  }
}
</script>

<template>
  <div class="space-y-6">
    <!-- Forms Grid -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
      <!-- Jadwalkan Vaksin -->
      <section v-if="canWriteHealth" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Jadwalkan Vaksinasi</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleScheduleVax">
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Nama Vaksin *</label>
              <input
                v-model="vaxForm.vaccine_name"
                type="text"
                required
                placeholder="ND-IB Live"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Target Penyakit</label>
              <input
                v-model="vaxForm.target_disease"
                type="text"
                placeholder="Newcastle Disease"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Tanggal Jadwal *</label>
            <input
              v-model="vaxForm.scheduled_date"
              type="date"
              required
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Rute *</label>
              <select
                v-model="vaxForm.route"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="drinking_water">Air Minum</option>
                <option value="oral">Oral</option>
                <option value="spray">Spray</option>
                <option value="eye_drop">Tetes Mata</option>
                <option value="subcutaneous">Subkutan</option>
                <option value="intramuscular">Intramuskular</option>
                <option value="immersion">Perendaman</option>
                <option value="other">Lainnya</option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Dosis</label>
              <input
                v-model="vaxForm.dosage"
                type="text"
                placeholder="1 dosis/ekor"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <button
            type="submit"
            :disabled="submittingVax"
            class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {{ submittingVax ? "Menyimpan..." : "Tambah Jadwal" }}
          </button>
        </form>
      </section>

      <!-- Catatan Kesehatan -->
      <section v-if="canWriteHealth" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Catat Kejadian Kesehatan</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRecordHealth">
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Kategori</label>
              <select
                v-model="healthForm.category"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="observation">Observasi</option>
                <option value="disease_suspected">Suspek Penyakit</option>
                <option value="treatment">Pengobatan</option>
                <option value="vaccination">Vaksinasi</option>
                <option value="other">Lainnya</option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu Observasi</label>
              <input
                v-model="healthForm.observed_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Deskripsi Kondisi / Temuan *</label>
            <input
              v-model="healthForm.description"
              type="text"
              required
              placeholder="Nafsu makan turun, lesu di pagi hari"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div class="grid grid-cols-3 gap-2">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Produk Obat</label>
              <input
                v-model="healthForm.treatment_product"
                type="text"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Dosis</label>
              <input
                v-model="healthForm.dosage"
                type="text"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Henti Obat (hr)</label>
              <input
                v-model="healthForm.withdrawal_days"
                type="number"
                min="0"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <button
            type="submit"
            :disabled="submittingHealth"
            class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {{ submittingHealth ? "Menyimpan..." : "Simpan Catatan" }}
          </button>
        </form>
      </section>

      <!-- Catat Mortalitas -->
      <section v-if="canWriteProduction" class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 class="text-sm font-semibold text-white">Catat Mortalitas</h3>
        <form class="mt-4 space-y-3" @submit.prevent="handleRecordMortality">
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Jumlah (ekor) *</label>
              <input
                v-model.number="mortalityForm.quantity"
                type="number"
                min="1"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu</label>
              <input
                v-model="mortalityForm.occurred_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Dugaan Penyebab</label>
            <input
              v-model="mortalityForm.suspected_cause"
              type="text"
              placeholder="Heat stress / DO rendah"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Catatan</label>
            <input
              v-model="mortalityForm.notes"
              type="text"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <button
            type="submit"
            :disabled="submittingMortality"
            class="w-full rounded-lg bg-rose-600 px-3 py-2 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
          >
            {{ submittingMortality ? "Memproses..." : "Catat Mortalitas" }}
          </button>
        </form>
      </section>
    </div>

    <!-- Vaccination Schedule Table -->
    <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
      <div class="border-b border-slate-800 px-5 py-3">
        <h3 class="text-sm font-semibold text-white">Jadwal Vaksinasi</h3>
      </div>
      <div class="overflow-x-auto">
        <table class="w-full text-left text-xs">
          <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
            <tr>
              <th class="px-4 py-2.5">Vaksin &amp; Penyakit</th>
              <th class="px-4 py-2.5">Tanggal</th>
              <th class="px-4 py-2.5">Rute &amp; Dosis</th>
              <th class="px-4 py-2.5">Status</th>
              <th class="px-4 py-2.5 text-right">Aksi</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-slate-800/70 text-slate-200">
            <tr v-if="loading && vaccinations.length === 0">
              <td colspan="5" class="px-4 py-6 text-center text-slate-500">Memuat jadwal...</td>
            </tr>
            <tr v-else-if="vaccinations.length === 0">
              <td colspan="5" class="px-4 py-6 text-center text-slate-500">Belum ada jadwal vaksinasi.</td>
            </tr>
            <tr v-for="v in vaccinations" :key="v.id">
              <td class="px-4 py-2.5 font-medium text-white">
                {{ v.vaccine_name }}
                <span v-if="v.target_disease" class="text-[11px] text-slate-400">
                  ({{ v.target_disease }})
                </span>
              </td>
              <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDate(v.scheduled_date) }}</td>
              <td class="px-4 py-2.5 text-slate-400">
                {{ v.route }} · {{ v.dosage ?? "—" }}
              </td>
              <td class="px-4 py-2.5">
                <span
                  class="rounded px-2 py-0.5 text-[10px] font-semibold uppercase"
                  :class="
                    v.status === 'completed'
                      ? 'bg-emerald-950/60 text-emerald-300'
                      : v.status === 'overdue'
                        ? 'bg-rose-950/60 text-rose-300'
                        : 'bg-slate-800 text-slate-300'
                  "
                >
                  {{ v.status }}
                </span>
              </td>
              <td class="px-4 py-2.5 text-right space-x-2">
                <button
                  v-if="canWriteHealth && v.status !== 'completed'"
                  type="button"
                  class="rounded border border-emerald-700/60 bg-emerald-950/40 px-2 py-1 text-[11px] text-emerald-300 hover:bg-emerald-900/50"
                  @click="handleUpdateVaxStatus(v.id, 'completed')"
                >
                  Selesai
                </button>
                <button
                  v-if="canWriteHealth && v.status === 'scheduled'"
                  type="button"
                  class="rounded border border-slate-700 bg-slate-800 px-2 py-1 text-[11px] text-slate-300 hover:bg-slate-700"
                  @click="handleUpdateVaxStatus(v.id, 'skipped')"
                >
                  Lewati
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <!-- Health & Mortalities History -->
    <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="border-b border-slate-800 px-5 py-3">
          <h3 class="text-sm font-semibold text-white">Riwayat Catatan Kesehatan</h3>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Waktu</th>
                <th class="px-4 py-2.5">Kategori</th>
                <th class="px-4 py-2.5">Deskripsi</th>
                <th class="px-4 py-2.5">Tindakan / Obat</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="healthRecords.length === 0">
                <td colspan="4" class="px-4 py-6 text-center text-slate-500">Belum ada catatan kesehatan.</td>
              </tr>
              <tr v-for="h in healthRecords" :key="h.id">
                <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDateTime(h.observed_at) }}</td>
                <td class="px-4 py-2.5 uppercase">{{ h.category }}</td>
                <td class="px-4 py-2.5 text-slate-300">{{ h.description }}</td>
                <td class="px-4 py-2.5 text-slate-400">
                  {{ h.treatment_product ?? "—" }}
                  <span v-if="h.dosage">({{ h.dosage }})</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
        <div class="border-b border-slate-800 px-5 py-3">
          <h3 class="text-sm font-semibold text-white">Riwayat Mortalitas</h3>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Waktu</th>
                <th class="px-4 py-2.5">Jumlah</th>
                <th class="px-4 py-2.5">Dugaan Penyebab</th>
                <th class="px-4 py-2.5">Catatan</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="mortalities.length === 0">
                <td colspan="4" class="px-4 py-6 text-center text-slate-500">Belum ada mortalitas tercatat.</td>
              </tr>
              <tr v-for="m in mortalities" :key="m.id">
                <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDateTime(m.occurred_at) }}</td>
                <td class="px-4 py-2.5 font-semibold text-rose-300 tabular-nums">
                  {{ formatInteger(m.quantity) }} ekor
                </td>
                <td class="px-4 py-2.5">{{ m.suspected_cause ?? "—" }}</td>
                <td class="px-4 py-2.5 text-slate-400">{{ m.notes ?? "—" }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>
