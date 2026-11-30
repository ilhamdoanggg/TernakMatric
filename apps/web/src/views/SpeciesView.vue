<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { formatDecimal, speciesCategoryLabel } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  FeedingGuidelineDto,
  GrowthStageDto,
  SpeciesCategory,
  SpeciesProfileDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const toast = ref<UiToast | null>(null);
const categoryFilter = ref<string>("ALL");

const selectedSpeciesId = ref<string>("");
const profiles = ref<SpeciesProfileDto[]>([]);
const selectedProfileId = ref<string>("");
const stages = ref<GrowthStageDto[]>([]);
const guidelines = ref<FeedingGuidelineDto[]>([]);

const canManageSpecies = computed(() => auth.hasPermission("species.manage"));

const filteredSpecies = computed(() => {
  if (categoryFilter.value === "ALL") return operations.species.value;
  return operations.species.value.filter(
    (s) => s.category === categoryFilter.value,
  );
});

const speciesForm = reactive({
  code: "",
  common_name: "",
  scientific_name: "",
  category: "fish" as SpeciesCategory,
  description: "",
});
const savingSpecies = ref(false);

const profileForm = reactive({
  code: "",
  name: "",
  production_system_id: "",
  parametersJson: '{"max_density_kg_m3": 35, "target_fcr": 1.3}',
});
const savingProfile = ref(false);

const stageForm = reactive({
  name: "",
  min_weight_g: "",
  max_weight_g: "",
  sort_order: 1,
});
const savingStage = ref(false);

const guidelineForm = reactive({
  growth_stage_id: "",
  feeding_rate_value: "",
  feeding_rate_basis: "percent_biomass",
  meals_per_day: "2",
  source: "",
});
const savingGuideline = ref(false);

async function loadPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    if (!selectedSpeciesId.value && operations.species.value[0]) {
      selectedSpeciesId.value = operations.species.value[0].id;
    }
    guidelines.value = await operations.services.species.listFeedingGuidelines();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat katalog spesies.",
    };
  } finally {
    loading.value = false;
  }
}

async function loadProfilesForSpecies(speciesId: string) {
  profiles.value = [];
  stages.value = [];
  selectedProfileId.value = "";
  if (!speciesId || !auth.hasOrganization.value) return;
  try {
    profiles.value = await operations.services.species.listSpeciesProfiles(speciesId);
    if (profiles.value[0]) {
      selectedProfileId.value = profiles.value[0].id;
    }
  } catch {
    profiles.value = [];
  }
}

async function loadStagesForProfile(profileId: string) {
  stages.value = [];
  if (!profileId || !auth.hasOrganization.value) return;
  try {
    stages.value = await operations.services.species.listGrowthStages(profileId);
    if (stages.value[0]) {
      guidelineForm.growth_stage_id = stages.value[0].id;
    }
  } catch {
    stages.value = [];
  }
}

watch(selectedSpeciesId, (id) => {
  void loadProfilesForSpecies(id);
});

watch(selectedProfileId, (id) => {
  void loadStagesForProfile(id);
});

async function handleCreateSpecies() {
  if (!speciesForm.code.trim() || !speciesForm.common_name.trim()) {
    toast.value = { type: "error", message: "Kode dan nama umum spesies wajib diisi." };
    return;
  }
  savingSpecies.value = true;
  try {
    const created = await operations.services.species.createCustomSpecies({
      code: speciesForm.code.trim().toUpperCase(),
      common_name: speciesForm.common_name.trim(),
      scientific_name: speciesForm.scientific_name.trim() || null,
      category: speciesForm.category,
      description: speciesForm.description.trim() || null,
    });
    speciesForm.code = "";
    speciesForm.scientific_name = "";
    speciesForm.common_name = "";
    speciesForm.description = "";
    await operations.refreshGlobalAndTenantCatalogs();
    selectedSpeciesId.value = created.id;
    toast.value = { type: "success", message: `Spesies kustom ${created.common_name} ditambahkan.` };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah spesies.",
    };
  } finally {
    savingSpecies.value = false;
  }
}

async function handleCreateProfile() {
  if (!selectedSpeciesId.value || !profileForm.code.trim() || !profileForm.name.trim()) {
    toast.value = { type: "error", message: "Pilih spesies serta isi kode dan nama profil." };
    return;
  }
  let parsedParams: Record<string, unknown>;
  try {
    parsedParams = JSON.parse(profileForm.parametersJson) as Record<string, unknown>;
  } catch {
    toast.value = { type: "error", message: "Format JSON parameter profil tidak valid." };
    return;
  }
  savingProfile.value = true;
  try {
    const created = await operations.services.species.createSpeciesProfile(
      selectedSpeciesId.value,
      {
        code: profileForm.code.trim(),
        name: profileForm.name.trim(),
        production_system_id: profileForm.production_system_id || null,
        parameters: parsedParams,
      },
    );
    profileForm.code = "";
    profileForm.name = "";
    await loadProfilesForSpecies(selectedSpeciesId.value);
    selectedProfileId.value = created.id;
    toast.value = { type: "success", message: `Profil produksi ${created.name} ditambahkan.` };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat profil produksi.",
    };
  } finally {
    savingProfile.value = false;
  }
}

async function handleCreateStage() {
  if (!selectedProfileId.value || !stageForm.name.trim()) {
    toast.value = { type: "error", message: "Pilih profil serta isi nama fase pertumbuhan." };
    return;
  }
  savingStage.value = true;
  try {
    await operations.services.species.createGrowthStage(selectedProfileId.value, {
      name: stageForm.name.trim(),
      min_weight_g: stageForm.min_weight_g.trim() || null,
      max_weight_g: stageForm.max_weight_g.trim() || null,
      sort_order: stageForm.sort_order,
    });
    stageForm.name = "";
    stageForm.sort_order += 1;
    await loadStagesForProfile(selectedProfileId.value);
    toast.value = { type: "success", message: "Fase pertumbuhan ditambahkan." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat fase pertumbuhan.",
    };
  } finally {
    savingStage.value = false;
  }
}

async function handleCreateGuideline() {
  if (!guidelineForm.growth_stage_id || !guidelineForm.feeding_rate_value.trim()) {
    toast.value = { type: "error", message: "Pilih fase pertumbuhan dan nilai rasio pakan." };
    return;
  }
  savingGuideline.value = true;
  try {
    await operations.services.species.createFeedingGuideline({
      growth_stage_id: guidelineForm.growth_stage_id,
      feeding_rate_value: guidelineForm.feeding_rate_value.trim(),
      feeding_rate_basis: guidelineForm.feeding_rate_basis,
      meals_per_day: guidelineForm.meals_per_day
        ? Number.parseInt(guidelineForm.meals_per_day, 10)
        : null,
      source: guidelineForm.source.trim() || null,
    });
    guidelineForm.feeding_rate_value = "";
    guidelineForm.source = "";
    guidelines.value = await operations.services.species.listFeedingGuidelines();
    toast.value = { type: "success", message: "Panduan pakan ditambahkan." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menambah panduan pakan.",
    };
  } finally {
    savingGuideline.value = false;
  }
}

async function handleToggleGuideline(g: FeedingGuidelineDto) {
  try {
    await operations.services.species.updateFeedingGuideline(g.id, {
      is_active: !g.is_active,
    });
    guidelines.value = await operations.services.species.listFeedingGuidelines();
    toast.value = { type: "success", message: "Status panduan pakan diperbarui." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui panduan pakan.",
    };
  }
}

async function handleDeleteGuideline(id: string) {
  try {
    await operations.services.species.deleteFeedingGuideline(id);
    guidelines.value = await operations.services.species.listFeedingGuidelines();
    toast.value = { type: "success", message: "Panduan pakan dihapus." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghapus panduan pakan.",
    };
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadPage();
});

onMounted(() => {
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
          Katalog Spesies, Profil &amp; Panduan Pakan
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Kelola parameter densitas berversi per spesies, fase pertumbuhan, dan aturan pemberian pakan.
        </p>
      </div>
      <div class="flex items-center gap-3">
        <select
          v-model="categoryFilter"
          aria-label="Filter Kategori Spesies"
          class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-slate-200"
        >
          <option value="ALL">Semua Kategori</option>
          <option value="fish">Ikan</option>
          <option value="crustacean">Krustasea</option>
          <option value="poultry">Unggas</option>
          <option value="mammal">Mamalia</option>
          <option value="mollusk">Moluska</option>
          <option value="insect">Serangga</option>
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

    <AuthRequiredBanner title="Masuk untuk Mengakses Katalog Spesies" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Custom Species Form -->
        <section
          v-if="canManageSpecies"
          class="rounded-xl border border-slate-800 bg-slate-900/70 p-5"
        >
          <h2 class="text-sm font-semibold text-white">Tambah Spesies Kustom Tenant</h2>
          <form class="mt-4 space-y-3" @submit.prevent="handleCreateSpecies">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kode *</label>
                <input
                  v-model="speciesForm.code"
                  type="text"
                  required
                  placeholder="LELE-SKG"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kategori</label>
                <select
                  v-model="speciesForm.category"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option value="fish">Ikan</option>
                  <option value="crustacean">Krustasea</option>
                  <option value="poultry">Unggas</option>
                  <option value="mammal">Mamalia</option>
                  <option value="mollusk">Moluska</option>
                  <option value="insect">Serangga</option>
                  <option value="other">Lainnya</option>
                </select>
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Nama Umum *</label>
              <input
                v-model="speciesForm.common_name"
                type="text"
                required
                placeholder="Lele Sangkuriang"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Nama Ilmiah</label>
              <input
                v-model="speciesForm.scientific_name"
                type="text"
                placeholder="Clarias gariepinus"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="savingSpecies"
              class="w-full rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingSpecies ? "Menyimpan..." : "Simpan Spesies" }}
            </button>
          </form>
        </section>

        <!-- Species Selector Table -->
        <section
          class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60"
          :class="canManageSpecies ? 'lg:col-span-2' : 'lg:col-span-3'"
        >
          <div class="border-b border-slate-800 px-5 py-3">
            <h2 class="text-sm font-semibold text-white">
              Daftar Spesies ({{ filteredSpecies.length }}) — klik baris untuk inspeksi profil
            </h2>
          </div>
          <div class="overflow-x-auto max-h-80">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-2.5">Nama Umum</th>
                  <th class="px-4 py-2.5">Nama Ilmiah</th>
                  <th class="px-4 py-2.5">Kategori</th>
                  <th class="px-4 py-2.5">Cakupan</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr
                  v-for="sp in filteredSpecies"
                  :key="sp.id"
                  class="cursor-pointer hover:bg-slate-800/40"
                  :class="selectedSpeciesId === sp.id ? 'bg-emerald-950/20' : ''"
                  @click="selectedSpeciesId = sp.id"
                >
                  <td class="px-4 py-2.5 font-semibold text-white">
                    {{ sp.common_name }}
                    <span class="ml-1 font-mono text-[10px] text-slate-400">({{ sp.code }})</span>
                  </td>
                  <td class="px-4 py-2.5 italic text-slate-300">{{ sp.scientific_name ?? "—" }}</td>
                  <td class="px-4 py-2.5">{{ speciesCategoryLabel(sp.category) }}</td>
                  <td class="px-4 py-2.5 text-[11px]">
                    <span class="rounded bg-slate-800 px-2 py-0.5 text-slate-300">
                      {{ sp.organization_id ? "Tenant Kustom" : "Global" }}
                    </span>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <!-- Profiles & Growth Stages -->
      <div v-if="selectedSpeciesId" class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h3 class="text-sm font-semibold text-white">
            Profil Produksi Berversi ({{ profiles.length }})
          </h3>
          <div class="space-y-2">
            <div
              v-for="p in profiles"
              :key="p.id"
              class="cursor-pointer rounded-lg border p-3 text-xs transition-colors"
              :class="
                selectedProfileId === p.id
                  ? 'border-emerald-600 bg-emerald-950/20'
                  : 'border-slate-800 bg-slate-950/60 hover:border-slate-700'
              "
              @click="selectedProfileId = p.id"
            >
              <div class="flex items-center justify-between font-semibold text-white">
                <span>{{ p.name }} ({{ p.code }})</span>
                <span class="text-emerald-300">v{{ p.version }}</span>
              </div>
              <pre class="mt-2 overflow-x-auto text-[11px] text-slate-400">{{ JSON.stringify(p.parameters) }}</pre>
            </div>
            <p v-if="profiles.length === 0" class="text-xs text-slate-500">
              Belum ada profil produksi pada spesies ini.
            </p>
          </div>

          <form
            v-if="canManageSpecies"
            class="border-t border-slate-800 pt-4 space-y-3"
            @submit.prevent="handleCreateProfile"
          >
            <div class="text-xs font-semibold text-slate-200">Buat Profil Baru</div>
            <div class="grid grid-cols-2 gap-3">
              <input
                v-model="profileForm.code"
                type="text"
                required
                placeholder="Kode (BIOFLOK-V1)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="profileForm.name"
                type="text"
                required
                placeholder="Nama Profil"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <textarea
              v-model="profileForm.parametersJson"
              rows="2"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 p-2 font-mono text-[11px] text-slate-200"
            />
            <button
              type="submit"
              :disabled="savingProfile"
              class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Tambah Profil
            </button>
          </form>
        </section>

        <!-- Growth Stages + Feeding Guideline Form -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
          <h3 class="text-sm font-semibold text-white">
            Fase Pertumbuhan Profil ({{ stages.length }})
          </h3>
          <div class="overflow-x-auto rounded-lg border border-slate-800">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-3 py-2">#</th>
                  <th class="px-3 py-2">Fase</th>
                  <th class="px-3 py-2">Bobot (g)</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="stages.length === 0">
                  <td colspan="3" class="px-3 py-4 text-center text-slate-500">
                    Pilih profil untuk melihat fase pertumbuhan.
                  </td>
                </tr>
                <tr v-for="st in stages" :key="st.id">
                  <td class="px-3 py-2 tabular-nums">{{ st.sort_order }}</td>
                  <td class="px-3 py-2 font-medium text-white">{{ st.name }}</td>
                  <td class="px-3 py-2 tabular-nums text-slate-400">
                    {{ st.min_weight_g ? formatDecimal(st.min_weight_g, 1) : "0" }} –
                    {{ st.max_weight_g ? formatDecimal(st.max_weight_g, 1) : "∞" }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <form
            v-if="canManageSpecies && selectedProfileId"
            class="grid grid-cols-2 gap-2 border-t border-slate-800 pt-4"
            @submit.prevent="handleCreateStage"
          >
            <input
              v-model="stageForm.name"
              type="text"
              required
              placeholder="Nama Fase (Starter)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model.number="stageForm.sort_order"
              type="number"
              min="1"
              placeholder="Urutan"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model="stageForm.min_weight_g"
              type="text"
              placeholder="Min bobot (g)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <input
              v-model="stageForm.max_weight_g"
              type="text"
              placeholder="Max bobot (g)"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
            />
            <button
              type="submit"
              :disabled="savingStage"
              class="col-span-2 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-700"
            >
              Tambah Fase
            </button>
          </form>
        </section>
      </div>

      <!-- Feeding Guidelines Table + Form -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
        <h2 class="text-sm font-semibold text-white">
          Panduan Pakan Aktif Organisasi ({{ guidelines.length }})
        </h2>

        <form
          v-if="canManageSpecies"
          class="grid grid-cols-1 gap-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4 sm:grid-cols-5"
          @submit.prevent="handleCreateGuideline"
        >
          <select
            v-model="guidelineForm.growth_stage_id"
            required
            class="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
          >
            <option value="" disabled>Pilih fase pertumbuhan...</option>
            <option v-for="st in stages" :key="st.id" :value="st.id">
              {{ st.name }} (Urutan {{ st.sort_order }})
            </option>
          </select>
          <input
            v-model="guidelineForm.feeding_rate_value"
            type="text"
            inputmode="decimal"
            required
            placeholder="Nilai rasio (misal 3.5)"
            class="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
          />
          <select
            v-model="guidelineForm.feeding_rate_basis"
            class="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
          >
            <option value="percent_biomass">% Biomassa</option>
            <option value="percent_body_weight">% Bobot Badan</option>
            <option value="gram_per_head_day">Gram / ekor / hari</option>
            <option value="kg_per_head_day">Kg / ekor / hari</option>
          </select>
          <input
            v-model="guidelineForm.meals_per_day"
            type="number"
            min="1"
            placeholder="Frekuensi / hari"
            class="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
          />
          <button
            type="submit"
            :disabled="savingGuideline"
            class="rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
          >
            Tambah Panduan
          </button>
        </form>

        <div class="overflow-x-auto rounded-lg border border-slate-800">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-4 py-2.5">Fase ID</th>
                <th class="px-4 py-2.5">Rasio</th>
                <th class="px-4 py-2.5">Basis</th>
                <th class="px-4 py-2.5">Frekuensi</th>
                <th class="px-4 py-2.5">Status</th>
                <th class="px-4 py-2.5 text-right">Aksi</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="guidelines.length === 0">
                <td colspan="6" class="px-4 py-6 text-center text-slate-500">
                  Belum ada panduan pakan tercatat.
                </td>
              </tr>
              <tr v-for="g in guidelines" :key="g.id">
                <td class="px-4 py-2.5 font-mono text-[11px]">{{ g.growth_stage_id.slice(0, 8) }}</td>
                <td class="px-4 py-2.5 font-semibold text-emerald-300 tabular-nums">
                  {{ formatDecimal(g.feeding_rate_value, 3) }}
                </td>
                <td class="px-4 py-2.5">{{ g.feeding_rate_basis }}</td>
                <td class="px-4 py-2.5">{{ g.meals_per_day ?? "—" }}x / hari</td>
                <td class="px-4 py-2.5">
                  <span
                    class="rounded px-2 py-0.5 text-[10px] font-semibold uppercase"
                    :class="g.is_active ? 'bg-emerald-950/60 text-emerald-300' : 'bg-slate-800 text-slate-400'"
                  >
                    {{ g.is_active ? "Aktif" : "Non-aktif" }}
                  </span>
                </td>
                <td class="px-4 py-2.5 text-right space-x-2">
                  <button
                    v-if="canManageSpecies"
                    type="button"
                    class="rounded border border-slate-700 bg-slate-800 px-2 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                    @click="handleToggleGuideline(g)"
                  >
                    {{ g.is_active ? "Nonaktifkan" : "Aktifkan" }}
                  </button>
                  <button
                    v-if="canManageSpecies"
                    type="button"
                    class="rounded border border-rose-800/60 bg-rose-950/40 px-2 py-1 text-[11px] text-rose-300 hover:bg-rose-900/50"
                    @click="handleDeleteGuideline(g.id)"
                  >
                    Hapus
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>
  </div>
</template>
