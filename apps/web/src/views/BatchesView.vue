<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { RouterLink } from "vue-router";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import {
  formatDate,
  formatDecimal,
  formatInteger,
  generateUuid,
  speciesCategoryLabel,
  todayDateInput,
} from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type { SpeciesProfileDto, UiToast } from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const statusFilter = ref<string>("ALL");
const loading = ref(false);
const submitting = ref(false);
const toast = ref<UiToast | null>(null);
const profilesForSpecies = ref<SpeciesProfileDto[]>([]);

const form = reactive({
  batch_code: "",
  species_id: "",
  production_profile_id: "",
  enclosure_id: "",
  start_date: "",
  target_end_date: "",
  initial_count: 100,
  initial_avg_weight_g: "",
  notes: "",
});

const filteredBatches = computed(() => {
  if (statusFilter.value === "ALL") {
    return operations.batchSummaries.value;
  }
  return operations.batchSummaries.value.filter(
    (b) => b.status === statusFilter.value,
  );
});

const speciesNameById = computed(
  () => new Map(operations.species.value.map((s) => [s.id, s])),
);
const enclosureNameById = computed(
  () => new Map(operations.enclosures.value.map((e) => [e.id, e])),
);

async function loadBatchesPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    if (!form.species_id && operations.species.value[0]) {
      form.species_id = operations.species.value[0].id;
    }
    if (!form.enclosure_id && operations.enclosures.value[0]) {
      form.enclosure_id = operations.enclosures.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat batch",
    };
  } finally {
    loading.value = false;
  }
}

watch(
  () => form.species_id,
  async (speciesId) => {
    form.production_profile_id = "";
    if (!speciesId || !auth.hasOrganization.value) {
      profilesForSpecies.value = [];
      return;
    }
    try {
      profilesForSpecies.value =
        await operations.services.species.listSpeciesProfiles(speciesId);
      if (profilesForSpecies.value[0]) {
        form.production_profile_id = profilesForSpecies.value[0].id;
      }
    } catch {
      profilesForSpecies.value = [];
    }
  },
);

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) {
      void loadBatchesPage();
    }
  },
);

onMounted(() => {
  if (!form.start_date) {
    form.start_date = todayDateInput();
  }
  void loadBatchesPage();
});

async function handleCreateBatch() {
  submitting.value = true;
  toast.value = null;
  try {
    const created = await operations.services.production.createBatch({
      batch_code: form.batch_code,
      species_id: form.species_id,
      production_profile_id: form.production_profile_id || null,
      enclosure_id: form.enclosure_id,
      start_date: form.start_date || todayDateInput(),
      target_end_date: form.target_end_date || null,
      initial_count: Number(form.initial_count),
      initial_avg_weight_g: form.initial_avg_weight_g.trim() || null,
      notes: form.notes.trim() || null,
      idempotency_key: generateUuid(),
    });
    toast.value = {
      type: "success",
      message: `Batch ${created.batch_code} berhasil dibuat.`,
    };
    form.batch_code = "";
    form.notes = "";
    await operations.refreshDashboard();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat batch",
    };
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <main class="space-y-8">
    <header class="flex flex-wrap items-end justify-between gap-4">
      <div>
        <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
          mod-production
        </p>
        <h1 class="mt-1 text-3xl font-bold text-white">
          Batch &amp; Siklus Produksi
        </h1>
        <p class="mt-1 text-xs text-slate-400">
          Buat cohort baru, filter status siklus, dan pantau populasi/pertumbuhan tiap batch.
        </p>
      </div>

      <button
        v-if="auth.hasOrganization.value"
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
        @click="loadBatchesPage"
      >
        {{ loading ? "Memuat..." : "Segarkan" }}
      </button>
    </header>

    <AlertBanner :toast="toast" @dismiss="toast = null" />
    <AuthRequiredBanner title="Masuk untuk Mengelola Batch Produksi" />

    <template v-if="auth.hasOrganization.value">
      <div class="grid gap-6 lg:grid-cols-3">
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5">
          <h2 class="text-base font-semibold text-white">Buat Batch Baru</h2>
          <p class="mt-1 text-xs text-slate-400">
            Menempatkan batch ke enclosure awal + menulis stok awal ke ledger.
          </p>

          <form class="mt-4 space-y-3" @submit.prevent="handleCreateBatch">
            <div>
              <label for="batch-code" class="block text-xs font-medium text-slate-300">
                Kode Batch
              </label>
              <input
                id="batch-code"
                v-model="form.batch_code"
                type="text"
                required
                placeholder="B-NILA-2612"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
              />
            </div>

            <div>
              <label for="batch-species" class="block text-xs font-medium text-slate-300">
                Spesies
              </label>
              <select
                id="batch-species"
                v-model="form.species_id"
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
              >
                <option value="" disabled>Pilih spesies...</option>
                <option
                  v-for="sp in operations.species.value"
                  :key="sp.id"
                  :value="sp.id"
                >
                  {{ sp.common_name }} ({{ speciesCategoryLabel(sp.category) }})
                </option>
              </select>
            </div>

            <div>
              <label for="batch-profile" class="block text-xs font-medium text-slate-300">
                Profil Produksi Berversi (opsional)
              </label>
              <select
                id="batch-profile"
                v-model="form.production_profile_id"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
              >
                <option value="">Tanpa profil khusus</option>
                <option
                  v-for="prof in profilesForSpecies"
                  :key="prof.id"
                  :value="prof.id"
                >
                  {{ prof.name }} (v{{ prof.version }})
                </option>
              </select>
            </div>

            <div>
              <label for="batch-enclosure" class="block text-xs font-medium text-slate-300">
                Enclosure Awal
              </label>
              <select
                id="batch-enclosure"
                v-model="form.enclosure_id"
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
              >
                <option value="" disabled>Pilih enclosure...</option>
                <option
                  v-for="enc in operations.enclosures.value"
                  :key="enc.id"
                  :value="enc.id"
                >
                  {{ enc.name }} ({{ enc.code }})
                </option>
              </select>
            </div>

            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="batch-start" class="block text-xs font-medium text-slate-300">
                  Tanggal Mulai
                </label>
                <input
                  id="batch-start"
                  v-model="form.start_date"
                  type="date"
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label for="batch-end" class="block text-xs font-medium text-slate-300">
                  Target Panen
                </label>
                <input
                  id="batch-end"
                  v-model="form.target_end_date"
                  type="date"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
                />
              </div>
            </div>

            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="batch-count" class="block text-xs font-medium text-slate-300">
                  Populasi Awal (ekor)
                </label>
                <input
                  id="batch-count"
                  v-model.number="form.initial_count"
                  type="number"
                  min="1"
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
                />
              </div>
              <div>
                <label for="batch-abw" class="block text-xs font-medium text-slate-300">
                  Bobot Awal (g/ekor)
                </label>
                <input
                  id="batch-abw"
                  v-model="form.initial_avg_weight_g"
                  type="text"
                  placeholder="15.5"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label for="batch-notes" class="block text-xs font-medium text-slate-300">
                Catatan
              </label>
              <textarea
                id="batch-notes"
                v-model="form.notes"
                rows="2"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white focus:border-emerald-500 focus:outline-none"
              />
            </div>

            <button
              type="submit"
              :disabled="submitting"
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ submitting ? "Menyimpan..." : "Simpan Batch Baru" }}
            </button>
          </form>
        </section>

        <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/70 lg:col-span-2">
          <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-5 py-4">
            <h2 class="text-base font-semibold text-white">Daftar Batch</h2>
            <div class="flex items-center gap-2">
              <label for="batch-status-filter" class="sr-only">Filter status</label>
              <select
                id="batch-status-filter"
                v-model="statusFilter"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200 focus:border-emerald-500 focus:outline-none"
              >
                <option value="ALL">Semua Status</option>
                <option value="active">active</option>
                <option value="planned">planned</option>
                <option value="harvesting">harvesting</option>
                <option value="completed">completed</option>
                <option value="cancelled">cancelled</option>
              </select>
            </div>
          </div>

          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="border-b border-slate-800 uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-3">Kode</th>
                  <th class="px-4 py-3">Spesies</th>
                  <th class="px-4 py-3">Enclosure</th>
                  <th class="px-4 py-3">Mulai</th>
                  <th class="px-4 py-3 text-right">Populasi</th>
                  <th class="px-4 py-3 text-right">Biomassa</th>
                  <th class="px-4 py-3">Status</th>
                  <th class="px-4 py-3 text-right">Aksi</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70">
                <tr v-if="filteredBatches.length === 0">
                  <td colspan="8" class="px-4 py-10 text-center text-slate-400">
                    Tidak ada batch pada filter ini.
                  </td>
                </tr>
                <tr
                  v-for="b in filteredBatches"
                  :key="b.id"
                  class="hover:bg-slate-800/40"
                >
                  <td class="px-4 py-3 font-mono font-semibold text-emerald-300">
                    {{ b.batch_code }}
                  </td>
                  <td class="px-4 py-3 text-slate-200">
                    {{ speciesNameById.get(b.species_id)?.common_name ?? b.species_id.slice(0, 8) }}
                  </td>
                  <td class="px-4 py-3 text-slate-300">
                    {{
                      b.active_enclosure_id
                        ? (enclosureNameById.get(b.active_enclosure_id)?.name ??
                          b.active_enclosure_id.slice(0, 8))
                        : "—"
                    }}
                  </td>
                  <td class="px-4 py-3 text-slate-400">{{ formatDate(b.start_date) }}</td>
                  <td class="px-4 py-3 text-right font-mono text-white">
                    {{ formatInteger(b.current_population) }}
                  </td>
                  <td class="px-4 py-3 text-right font-mono text-slate-200">
                    {{
                      b.estimated_biomass?.value
                        ? `${formatDecimal(b.estimated_biomass.value, 2)} kg`
                        : "—"
                    }}
                  </td>
                  <td class="px-4 py-3 uppercase text-slate-300">{{ b.status }}</td>
                  <td class="px-4 py-3 text-right">
                    <RouterLink
                      :to="`/batches/${b.id}`"
                      class="rounded border border-emerald-800/60 bg-emerald-950/60 px-2.5 py-1 font-semibold text-emerald-300 hover:bg-emerald-900/60"
                    >
                      Detail
                    </RouterLink>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </template>
  </main>
</template>
