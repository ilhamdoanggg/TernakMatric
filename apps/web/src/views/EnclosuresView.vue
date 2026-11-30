<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { formatDateTime, formatDecimal, toIsoUtcOrNow } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  CalculationResultCapacityEvaluation,
  DeviceDto,
  EnclosureDto,
  EnclosureGeometry,
  EnvironmentReadingDto,
  RegisterIotDeviceResponse,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const savingEnclosure = ref(false);
const computingCap = ref(false);
const savingReading = ref(false);
const toast = ref<UiToast | null>(null);

const selectedEnclosureId = ref<string>("");
const selectedEnclosure = computed<EnclosureDto | null>(
  () =>
    operations.enclosures.value.find((e) => e.id === selectedEnclosureId.value) ??
    null,
);
const readings = ref<EnvironmentReadingDto[]>([]);
const capacityResult = ref<CalculationResultCapacityEvaluation | null>(null);
const devices = ref<DeviceDto[]>([]);
const latestIotCred = ref<RegisterIotDeviceResponse | null>(null);
const registeringIot = ref(false);
const ingestingKey = ref(false);
const farmFilter = ref<string>("ALL");

const iotDevices = computed(() =>
  devices.value.filter((d) => d.platform === "iot"),
);

const canManageFarm = computed(() => auth.hasPermission("farm.manage"));
const canWriteEnv = computed(() => auth.hasPermission("environment.write"));
const canManageOrg = computed(() => auth.hasPermission("org.manage"));

const filteredEnclosures = computed(() => {
  if (farmFilter.value === "ALL") return operations.enclosures.value;
  return operations.enclosures.value.filter((e) => e.farm_id === farmFilter.value);
});

const farmNameById = computed(
  () => new Map(operations.farms.value.map((f) => [f.id, f.name])),
);
const unitTypeNameById = computed(
  () => new Map(operations.unitTypes.value.map((u) => [u.id, u.name])),
);
const metricById = computed(
  () => new Map(operations.environmentMetrics.value.map((m) => [m.id, m])),
);

const enclosureForm = reactive({
  farm_id: "",
  unit_type_id: "",
  production_system_id: "",
  code: "",
  name: "",
  shape: "rectangle" as "rectangle" | "circle" | "area_only",
  length_m: "",
  width_m: "",
  diameter_m: "",
  average_depth_m: "",
  area_m2: "",
  volume_m3: "",
  capacity_unit: "kg",
});

const capacityForm = reactive({
  requested_addition: "100",
  parameter_version: "",
});

const readingForm = reactive({
  metric_id: "",
  metric_value: "",
  unit: "",
  measured_at: "",
  notes: "",
  source_mode: "manual" as "manual" | "iot",
});

const iotForm = reactive({
  device_public_id: "",
  device_label: "",
  unit_id: "",
});

const iotKeyIngestForm = reactive({
  device_key: "",
  metric_id: "",
  metric_value: "",
});

async function loadPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    try {
      devices.value = await operations.services.sync.listDevices();
    } catch {
      devices.value = [];
    }
    if (!enclosureForm.farm_id && operations.farms.value[0]) {
      enclosureForm.farm_id = operations.farms.value[0].id;
    }
    if (!enclosureForm.unit_type_id && operations.unitTypes.value[0]) {
      enclosureForm.unit_type_id = operations.unitTypes.value[0].id;
    }
    if (!enclosureForm.production_system_id && operations.productionSystems.value[0]) {
      enclosureForm.production_system_id = operations.productionSystems.value[0].id;
    }
    if (!selectedEnclosureId.value && operations.enclosures.value[0]) {
      selectedEnclosureId.value = operations.enclosures.value[0].id;
    }
    if (!readingForm.metric_id && operations.environmentMetrics.value[0]) {
      const m = operations.environmentMetrics.value[0];
      readingForm.metric_id = m.id;
      readingForm.unit = m.default_unit;
      iotKeyIngestForm.metric_id = m.id;
    }
    if (!iotForm.unit_id && operations.enclosures.value[0]) {
      iotForm.unit_id = operations.enclosures.value[0].id;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat data kandang.",
    };
  } finally {
    loading.value = false;
  }
}

async function loadSelectedEnclosureReadings(id: string) {
  if (!id || !auth.hasOrganization.value) {
    readings.value = [];
    return;
  }
  try {
    readings.value = await operations.services.enclosure.listEnclosureReadings(id);
  } catch {
    readings.value = [];
  }
}

watch(selectedEnclosureId, (id) => {
  capacityResult.value = null;
  if (id) {
    void loadSelectedEnclosureReadings(id);
  }
});

watch(
  () => readingForm.metric_id,
  (metricId) => {
    const metric = metricById.value.get(metricId);
    if (metric) {
      readingForm.unit = metric.default_unit;
    }
  },
);

function buildGeometryPayload(): EnclosureGeometry | null {
  if (
    enclosureForm.shape === "rectangle" &&
    enclosureForm.length_m.trim() &&
    enclosureForm.width_m.trim()
  ) {
    return {
      shape: "rectangle",
      length_m: enclosureForm.length_m.trim(),
      width_m: enclosureForm.width_m.trim(),
      average_depth_m: enclosureForm.average_depth_m.trim() || null,
    };
  }
  if (enclosureForm.shape === "circle" && enclosureForm.diameter_m.trim()) {
    return {
      shape: "circle",
      diameter_m: enclosureForm.diameter_m.trim(),
      average_depth_m: enclosureForm.average_depth_m.trim() || null,
    };
  }
  if (enclosureForm.shape === "area_only" && enclosureForm.area_m2.trim()) {
    return {
      shape: "area_only",
      area_m2: enclosureForm.area_m2.trim(),
    };
  }
  return null;
}

async function handleCreateEnclosure() {
  if (!enclosureForm.farm_id || !enclosureForm.unit_type_id || !enclosureForm.code.trim() || !enclosureForm.name.trim()) {
    toast.value = { type: "error", message: "Farm, tipe unit, kode, dan nama wajib diisi." };
    return;
  }
  savingEnclosure.value = true;
  try {
    const created = await operations.services.enclosure.createEnclosure({
      farm_id: enclosureForm.farm_id,
      unit_type_id: enclosureForm.unit_type_id,
      production_system_id: enclosureForm.production_system_id || null,
      code: enclosureForm.code.trim(),
      name: enclosureForm.name.trim(),
      geometry: buildGeometryPayload(),
      area_m2: enclosureForm.area_m2.trim() || null,
      volume_m3: enclosureForm.volume_m3.trim() || null,
      capacity_unit: enclosureForm.capacity_unit.trim() || null,
    });
    enclosureForm.code = "";
    enclosureForm.name = "";
    enclosureForm.length_m = "";
    enclosureForm.width_m = "";
    enclosureForm.diameter_m = "";
    enclosureForm.average_depth_m = "";
    enclosureForm.area_m2 = "";
    enclosureForm.volume_m3 = "";
    selectedEnclosureId.value = created.id;
    toast.value = { type: "success", message: `Kandang ${created.name} berhasil ditambahkan.` };
    await operations.refreshGlobalAndTenantCatalogs();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat kandang/kolam.",
    };
  } finally {
    savingEnclosure.value = false;
  }
}

async function handleToggleEnclosureActive(enc: EnclosureDto) {
  const nextStatus = enc.status === "active" ? "inactive" : "active";
  try {
    await operations.services.enclosure.updateEnclosure(enc.id, {
      status: nextStatus,
    });
    toast.value = {
      type: "success",
      message: `Status ${enc.name} diubah menjadi ${nextStatus}.`,
    };
    await operations.refreshGlobalAndTenantCatalogs();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui status kandang.",
    };
  }
}

async function handleCalculateCapacity() {
  if (!selectedEnclosureId.value) return;
  computingCap.value = true;
  try {
    capacityResult.value = await operations.services.enclosure.calculateCapacity(
      selectedEnclosureId.value,
      {
        requested_addition: capacityForm.requested_addition.trim() || "0",
        parameter_version: capacityForm.parameter_version
          ? Number.parseInt(capacityForm.parameter_version, 10)
          : null,
      },
    );
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mengevaluasi kapasitas.",
    };
  } finally {
    computingCap.value = false;
  }
}

async function handleRecordReading() {
  const metric = metricById.value.get(readingForm.metric_id);
  if (!selectedEnclosureId.value || !metric || !readingForm.metric_value.trim()) {
    toast.value = { type: "error", message: "Pilih metrik dan masukkan nilai pengukuran." };
    return;
  }
  savingReading.value = true;
  try {
    const measuredAt = toIsoUtcOrNow(readingForm.measured_at);
    if (readingForm.source_mode === "iot") {
      await operations.services.enclosure.ingestIotReading({
        enclosure_id: selectedEnclosureId.value,
        metric_code: metric.code,
        metric_value: readingForm.metric_value.trim(),
        unit: readingForm.unit.trim() || metric.default_unit,
        measured_at: measuredAt,
      });
    } else {
      await operations.services.enclosure.recordManualReading({
        enclosure_id: selectedEnclosureId.value,
        metric_id: metric.id,
        metric_value: readingForm.metric_value.trim(),
        unit: readingForm.unit.trim() || metric.default_unit,
        measured_at: measuredAt,
        notes: readingForm.notes.trim() || null,
      });
    }
    readingForm.metric_value = "";
    readingForm.notes = "";
    toast.value = { type: "success", message: "Pembacaan lingkungan berhasil disimpan." };
    await loadSelectedEnclosureReadings(selectedEnclosureId.value);
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menyimpan pembacaan lingkungan.",
    };
  } finally {
    savingReading.value = false;
  }
}

async function handleRegisterIotDevice() {
  if (!iotForm.device_public_id.trim() || !iotForm.device_label.trim()) {
    toast.value = { type: "error", message: "ID publik dan label perangkat IoT wajib diisi." };
    return;
  }
  registeringIot.value = true;
  try {
    const res = await operations.services.sync.registerIotDevice({
      device_public_id: iotForm.device_public_id.trim(),
      device_label: iotForm.device_label.trim(),
      unit_id: iotForm.unit_id || null,
    });
    latestIotCred.value = res;
    iotKeyIngestForm.device_key = res.api_key;
    iotForm.device_public_id = "";
    iotForm.device_label = "";
    devices.value = await operations.services.sync.listDevices();
    toast.value = { type: "success", message: "Perangkat IoT terdaftar. Simpan API key segera!" };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mendaftarkan perangkat IoT.",
    };
  } finally {
    registeringIot.value = false;
  }
}

async function handleRotateIotKey(deviceId: string) {
  try {
    const res = await operations.services.sync.rotateIotDeviceKey(deviceId);
    latestIotCred.value = res;
    iotKeyIngestForm.device_key = res.api_key;
    devices.value = await operations.services.sync.listDevices();
    toast.value = { type: "success", message: "API key IoT berhasil dirotasi." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal merotasi API key IoT.",
    };
  }
}

async function handleRevokeIotDevice(deviceId: string) {
  try {
    await operations.services.sync.revokeDevice(deviceId);
    devices.value = await operations.services.sync.listDevices();
    toast.value = { type: "success", message: "Perangkat IoT dicabut." };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencabut perangkat IoT.",
    };
  }
}

async function handleIngestViaDeviceKey() {
  const metric = metricById.value.get(iotKeyIngestForm.metric_id);
  if (!iotKeyIngestForm.device_key.trim() || !metric || !iotKeyIngestForm.metric_value.trim()) {
    toast.value = { type: "error", message: "API key perangkat, metrik, dan nilai wajib diisi." };
    return;
  }
  ingestingKey.value = true;
  try {
    const reading = await operations.services.sync.ingestIotReading(
      iotKeyIngestForm.device_key.trim(),
      {
        enclosure_id: selectedEnclosureId.value || null,
        metric_code: metric.code,
        metric_value: iotKeyIngestForm.metric_value.trim(),
        unit: metric.default_unit,
        measured_at: toIsoUtcOrNow(""),
      },
    );
    iotKeyIngestForm.metric_value = "";
    const alertNote = reading.evaluation?.is_breach
      ? ` Peringatan: ${reading.evaluation.message}`
      : "";
    toast.value = {
      type: reading.evaluation?.is_breach ? "error" : "success",
      message: `Data sensor IoT V2 tercatat.${alertNote}`,
    };
    if (selectedEnclosureId.value) {
      await loadSelectedEnclosureReadings(selectedEnclosureId.value);
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal ingest data lewat X-Device-Key.",
    };
  } finally {
    ingestingKey.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) {
    await loadPage();
  }
});

onMounted(() => {
  if (!readingForm.measured_at) {
    readingForm.measured_at = new Date().toISOString().slice(0, 16);
  }
  if (auth.hasOrganization.value) {
    void loadPage();
  }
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
          Kandang, Kolam &amp; Lingkungan
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Kelola unit produksi, cek kapasitas densitas, dan catat metrik lingkungan manual maupun IoT.
        </p>
      </div>
      <div class="flex items-center gap-3">
        <select
          v-model="farmFilter"
          aria-label="Filter Farm"
          class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-slate-200"
        >
          <option value="ALL">Semua Farm</option>
          <option v-for="f in operations.farms.value" :key="f.id" :value="f.id">
            {{ f.name }}
          </option>
        </select>
        <button
          type="button"
          :disabled="loading"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
          @click="loadPage"
        >
          {{ loading ? "Memuat..." : "Muat Ulang" }}
        </button>
      </div>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengelola Kandang &amp; Kolam" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Create Form -->
        <section
          v-if="canManageFarm"
          class="rounded-xl border border-slate-800 bg-slate-900/70 p-6"
        >
          <h2 class="text-sm font-semibold text-white">Tambah Kandang / Kolam</h2>
          <form class="mt-4 space-y-3" @submit.prevent="handleCreateEnclosure">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Farm *</label>
              <select
                v-model="enclosureForm.farm_id"
                required
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              >
                <option value="" disabled>Pilih farm...</option>
                <option v-for="f in operations.farms.value" :key="f.id" :value="f.id">
                  {{ f.name }}
                </option>
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Tipe Unit *</label>
                <select
                  v-model="enclosureForm.unit_type_id"
                  required
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option v-for="u in operations.unitTypes.value" :key="u.id" :value="u.id">
                    {{ u.name }}
                  </option>
                </select>
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Sistem Produksi</label>
                <select
                  v-model="enclosureForm.production_system_id"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                >
                  <option value="">Opsional</option>
                  <option
                    v-for="sys in operations.productionSystems.value"
                    :key="sys.id"
                    :value="sys.id"
                  >
                    {{ sys.name }}
                  </option>
                </select>
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-xs text-slate-400">Kode *</label>
                <input
                  v-model="enclosureForm.code"
                  type="text"
                  required
                  placeholder="KLM-A1"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">Nama Unit *</label>
                <input
                  v-model="enclosureForm.name"
                  type="text"
                  required
                  placeholder="Kolam Bioflok A1"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Bentuk Geometri</label>
              <select
                v-model="enclosureForm.shape"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              >
                <option value="rectangle">Persegi Panjang (P × L × Dalam)</option>
                <option value="circle">Bundar / Bioflok (Diameter × Dalam)</option>
                <option value="area_only">Luas Area Saja (m²)</option>
              </select>
            </div>
            <div v-if="enclosureForm.shape === 'rectangle'" class="grid grid-cols-3 gap-2">
              <input
                v-model="enclosureForm.length_m"
                type="text"
                inputmode="decimal"
                placeholder="Panjang (m)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="enclosureForm.width_m"
                type="text"
                inputmode="decimal"
                placeholder="Lebar (m)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="enclosureForm.average_depth_m"
                type="text"
                inputmode="decimal"
                placeholder="Dalam (m)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
              />
            </div>
            <div v-else-if="enclosureForm.shape === 'circle'" class="grid grid-cols-2 gap-2">
              <input
                v-model="enclosureForm.diameter_m"
                type="text"
                inputmode="decimal"
                placeholder="Diameter (m)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
              />
              <input
                v-model="enclosureForm.average_depth_m"
                type="text"
                inputmode="decimal"
                placeholder="Dalam (m)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label class="mb-1 block text-[11px] text-slate-400">Luas (m²)</label>
                <input
                  v-model="enclosureForm.area_m2"
                  type="text"
                  inputmode="decimal"
                  placeholder="opsional"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
              </div>
              <div>
                <label class="mb-1 block text-[11px] text-slate-400">Volume (m³)</label>
                <input
                  v-model="enclosureForm.volume_m3"
                  type="text"
                  inputmode="decimal"
                  placeholder="opsional"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-200"
                />
              </div>
            </div>
            <button
              type="submit"
              :disabled="savingEnclosure"
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingEnclosure ? "Menyimpan..." : "Simpan Unit Produksi" }}
            </button>
          </form>
        </section>

        <!-- Enclosures List -->
        <section
          class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60"
          :class="canManageFarm ? 'lg:col-span-2' : 'lg:col-span-3'"
        >
          <div class="border-b border-slate-800 px-5 py-4">
            <h2 class="text-sm font-semibold text-white">
              Daftar Kandang / Kolam ({{ filteredEnclosures.length }})
            </h2>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-4 py-3">Unit</th>
                  <th class="px-4 py-3">Farm &amp; Tipe</th>
                  <th class="px-4 py-3">Dimensi</th>
                  <th class="px-4 py-3">Status</th>
                  <th class="px-4 py-3 text-right">Aksi</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="filteredEnclosures.length === 0">
                  <td colspan="5" class="px-4 py-8 text-center text-slate-500">
                    Belum ada unit kandang/kolam.
                  </td>
                </tr>
                <tr
                  v-for="enc in filteredEnclosures"
                  :key="enc.id"
                  class="cursor-pointer transition-colors hover:bg-slate-800/40"
                  :class="selectedEnclosureId === enc.id ? 'bg-emerald-950/20' : ''"
                  @click="selectedEnclosureId = enc.id"
                >
                  <td class="px-4 py-3">
                    <div class="font-semibold text-white">{{ enc.name }}</div>
                    <div class="font-mono text-[11px] text-slate-400">{{ enc.code }}</div>
                  </td>
                  <td class="px-4 py-3">
                    <div>{{ farmNameById.get(enc.farm_id) ?? "—" }}</div>
                    <div class="text-[11px] text-slate-400">
                      {{ unitTypeNameById.get(enc.unit_type_id) ?? "—" }}
                    </div>
                  </td>
                  <td class="px-4 py-3 text-slate-300 tabular-nums">
                    <span v-if="enc.area_m2">{{ formatDecimal(enc.area_m2, 2) }} m²</span>
                    <span v-if="enc.volume_m3" class="ml-2 text-slate-400">
                      ({{ formatDecimal(enc.volume_m3, 2) }} m³)
                    </span>
                    <span v-if="!enc.area_m2 && !enc.volume_m3">—</span>
                  </td>
                  <td class="px-4 py-3">
                    <span
                      class="rounded px-2 py-0.5 text-[10px] font-semibold uppercase"
                      :class="enc.status === 'active' ? 'bg-emerald-950/60 text-emerald-300' : 'bg-slate-800 text-slate-400'"
                    >
                      {{ enc.status }}
                    </span>
                  </td>
                  <td class="px-4 py-3 text-right">
                    <button
                      v-if="canManageFarm"
                      type="button"
                      class="rounded border border-slate-700 bg-slate-800 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                      @click.stop="handleToggleEnclosureActive(enc)"
                    >
                      {{ enc.status === "active" ? "Nonaktifkan" : "Aktifkan" }}
                    </button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <!-- Selected Enclosure Inspector: Capacity & Environment -->
      <section
        v-if="selectedEnclosure"
        class="grid grid-cols-1 gap-6 lg:grid-cols-2"
      >
        <!-- Capacity Evaluator -->
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-6">
          <h2 class="text-sm font-semibold text-white">
            Evaluasi Kapasitas — {{ selectedEnclosure.name }}
          </h2>
          <p class="mt-0.5 text-xs text-slate-400">
            Menghitung utilisasi kapasitas berdasarkan parameter profil spesies.
          </p>
          <form class="mt-4 flex flex-wrap gap-3" @submit.prevent="handleCalculateCapacity">
            <input
              v-model="capacityForm.requested_addition"
              type="text"
              inputmode="decimal"
              required
              placeholder="Tambahan populasi / kg (misal 100)"
              class="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
            />
            <button
              type="submit"
              :disabled="computingCap"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ computingCap ? "Menghitung..." : "Hitung Kapasitas" }}
            </button>
          </form>

          <div
            v-if="capacityResult"
            class="mt-4 rounded-lg border border-slate-800 bg-slate-950/60 p-4 text-xs space-y-2"
          >
            <div class="flex items-center justify-between">
              <span class="text-slate-400">Status Kapasitas</span>
              <span
                class="rounded px-2 py-0.5 text-[10px] font-semibold uppercase"
                :class="!capacityResult.value.fits ? 'bg-rose-950/60 text-rose-300' : 'bg-emerald-950/60 text-emerald-300'"
              >
                {{ !capacityResult.value.fits ? "Melebihi Batas" : "Aman (Muat)" }}
              </span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-400">Okupansi Saat Ini → Proyeksi:</span>
              <span class="font-semibold text-white">
                {{ formatDecimal(capacityResult.value.current_occupancy, 2) }} →
                {{ formatDecimal(capacityResult.value.projected_occupancy, 2) }} {{ capacityResult.unit }}
              </span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-400">Batas Maksimum:</span>
              <span class="font-semibold text-white">
                {{ formatDecimal(capacityResult.value.max_capacity, 2) }} {{ capacityResult.unit }}
              </span>
            </div>
            <div class="flex justify-between">
              <span class="text-slate-400">Utilisasi:</span>
              <span class="font-semibold text-emerald-300">
                {{ formatDecimal(capacityResult.value.utilization_percent, 1) }}%
              </span>
            </div>
          </div>
        </div>

        <!-- Environment Readings -->
        <div class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold text-white">
              Monitoring Lingkungan — {{ selectedEnclosure.code }}
            </h2>
          </div>

          <form
            v-if="canWriteEnv"
            class="grid grid-cols-1 gap-3 sm:grid-cols-2"
            @submit.prevent="handleRecordReading"
          >
            <div>
              <label class="mb-1 block text-xs text-slate-400">Metrik</label>
              <select
                v-model="readingForm.metric_id"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option
                  v-for="m in operations.environmentMetrics.value"
                  :key="m.id"
                  :value="m.id"
                >
                  {{ m.name }} ({{ m.default_unit }})
                </option>
              </select>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Nilai &amp; Sumber</label>
              <div class="flex gap-2">
                <input
                  v-model="readingForm.metric_value"
                  type="text"
                  inputmode="decimal"
                  required
                  placeholder="28.5"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
                />
                <select
                  v-model="readingForm.source_mode"
                  class="rounded-lg border border-slate-700 bg-slate-950 px-2 py-2 text-xs text-slate-200"
                >
                  <option value="manual">Manual</option>
                  <option value="iot">IoT</option>
                </select>
              </div>
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Waktu Ukur</label>
              <input
                v-model="readingForm.measured_at"
                type="datetime-local"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div v-if="readingForm.source_mode === 'manual'">
              <label class="mb-1 block text-xs text-slate-400">Catatan</label>
              <input
                v-model="readingForm.notes"
                type="text"
                placeholder="opsional"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
            </div>
            <div class="sm:col-span-2 flex justify-end">
              <button
                type="submit"
                :disabled="savingReading"
                class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
              >
                {{ savingReading ? "Menyimpan..." : "Catat Pembacaan" }}
              </button>
            </div>
          </form>

          <div class="overflow-x-auto rounded-lg border border-slate-800">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-3 py-2">Waktu</th>
                  <th class="px-3 py-2">Metrik</th>
                  <th class="px-3 py-2">Nilai</th>
                  <th class="px-3 py-2">Sumber</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="readings.length === 0">
                  <td colspan="4" class="px-3 py-5 text-center text-slate-500">
                    Belum ada pembacaan lingkungan di unit ini.
                  </td>
                </tr>
                <tr v-for="r in readings" :key="r.id">
                  <td class="px-3 py-2 whitespace-nowrap">{{ formatDateTime(r.measured_at) }}</td>
                  <td class="px-3 py-2">
                    <div>{{ metricById.get(r.metric_id)?.name ?? r.metric_id }}</div>
                    <div
                      v-if="r.evaluation && (r.evaluation.is_breach || r.evaluation.near_boundary)"
                      class="text-[10px]"
                      :class="r.evaluation.is_breach ? 'text-red-300' : 'text-amber-300'"
                    >
                      {{ r.evaluation.message }}
                    </div>
                  </td>
                  <td class="px-3 py-2 font-semibold text-emerald-300 tabular-nums">
                    {{ formatDecimal(r.metric_value, 2) }} {{ r.unit }}
                  </td>
                  <td class="px-3 py-2 text-slate-400 uppercase">{{ r.source }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>

      <!-- IoT V2 Sensors & API Key Ingestion -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-5">
        <div>
          <h2 class="text-sm font-semibold text-white">Perangkat Sensor IoT V2 &amp; Uji Key (`X-Device-Key`)</h2>
          <p class="text-xs text-slate-400">
            Terbitkan API key perangkat khusus unit/kandang untuk ingest pembacaan otomatis beserta evaluasi ambang profil spesies.
          </p>
        </div>

        <div
          v-if="latestIotCred"
          class="rounded-lg border border-amber-700/60 bg-amber-950/50 p-4 text-xs space-y-1"
        >
          <div class="font-semibold text-amber-200">
            API Key Sensor IoT ({{ latestIotCred.device.device_label }} — salin sekarang, hanya tampil sekali)
          </div>
          <code class="block break-all rounded bg-slate-950 px-3 py-2 font-mono text-emerald-300">
            {{ latestIotCred.api_key }}
          </code>
        </div>

        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <form
            v-if="canManageOrg"
            class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4"
            @submit.prevent="handleRegisterIotDevice"
          >
            <h3 class="text-xs font-semibold uppercase text-slate-300">Daftarkan Sensor IoT Baru</h3>
            <div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
              <input v-model="iotForm.device_public_id" type="text" required placeholder="ID Sensor (DO-KOLAM-1)" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <input v-model="iotForm.device_label" type="text" required placeholder="Label Perangkat" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <select v-model="iotForm.unit_id" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200">
                <option value="">Semua Unit Organisasi</option>
                <option v-for="e in operations.enclosures.value" :key="e.id" :value="e.id">{{ e.name }}</option>
              </select>
            </div>
            <button type="submit" :disabled="registeringIot" class="rounded bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white">
              {{ registeringIot ? "Membuat..." : "Terbitkan Sensor Key" }}
            </button>
          </form>

          <form
            class="space-y-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4"
            @submit.prevent="handleIngestViaDeviceKey"
          >
            <h3 class="text-xs font-semibold uppercase text-slate-300">Simulasi Push Sensor (`POST /api/v1/iot/ingest`)</h3>
            <div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
              <input v-model="iotKeyIngestForm.device_key" type="text" required placeholder="tm_iot_..." class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
              <select v-model="iotKeyIngestForm.metric_id" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200">
                <option v-for="m in operations.environmentMetrics.value" :key="m.id" :value="m.id">{{ m.code }} ({{ m.default_unit }})</option>
              </select>
              <input v-model="iotKeyIngestForm.metric_value" type="text" required placeholder="Nilai" class="rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-200" />
            </div>
            <button type="submit" :disabled="ingestingKey" class="rounded border border-emerald-700 bg-emerald-950/60 px-3 py-1.5 text-xs font-semibold text-emerald-300">
              {{ ingestingKey ? "Mengirim..." : "Kirim Pembacaan Sensor" }}
            </button>
          </form>
        </div>

        <div class="overflow-x-auto rounded-lg border border-slate-800">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-3 py-2">Sensor</th>
                <th class="px-3 py-2">Prefix Key</th>
                <th class="px-3 py-2">Last Seen</th>
                <th class="px-3 py-2">Status</th>
                <th class="px-3 py-2 text-right">Aksi</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="iotDevices.length === 0">
                <td colspan="5" class="px-3 py-4 text-center text-slate-500">
                  Belum ada perangkat sensor IoT terdaftar.
                </td>
              </tr>
              <tr v-for="dev in iotDevices" :key="dev.id">
                <td class="px-3 py-2">
                  <div class="font-medium text-white">{{ dev.device_label }}</div>
                  <div class="text-[11px] text-slate-400">{{ dev.device_public_id }}</div>
                </td>
                <td class="px-3 py-2 font-mono text-slate-300">{{ dev.api_key_prefix ?? "—" }}</td>
                <td class="px-3 py-2 text-slate-400">{{ formatDateTime(dev.last_seen_at) }}</td>
                <td class="px-3 py-2">
                  <span
                    class="rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase"
                    :class="dev.revoked_at ? 'bg-red-950 text-red-300' : 'bg-emerald-950 text-emerald-300'"
                  >
                    {{ dev.revoked_at ? "Revoked" : "Active" }}
                  </span>
                </td>
                <td class="px-3 py-2 text-right space-x-2">
                  <button
                    v-if="canManageOrg && !dev.revoked_at"
                    type="button"
                    class="rounded border border-slate-700 px-2 py-1 text-[11px] text-amber-300 hover:bg-slate-800"
                    @click="handleRotateIotKey(dev.id)"
                  >
                    Rotasi Key
                  </button>
                  <button
                    v-if="canManageOrg && !dev.revoked_at"
                    type="button"
                    class="rounded border border-red-900/70 px-2 py-1 text-[11px] text-red-300 hover:bg-red-950"
                    @click="handleRevokeIotDevice(dev.id)"
                  >
                    Cabut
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
