<script setup lang="ts">
import { onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { formatDateTime, generateUuid } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  ConflictResolution,
  OutboxChangeEvent,
  SyncConflictRecord,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const toast = ref<UiToast | null>(null);
const conflicts = ref<SyncConflictRecord[]>([]);
const pullEvents = ref<OutboxChangeEvent[]>([]);
const pullLastCursor = ref<number>(0);

const registeredDeviceId = ref<string>("");
const deviceForm = reactive({
  device_label: "",
  platform: "android",
});
const registeringDevice = ref(false);

const pullForm = reactive({
  cursor: 0,
  limit: 50,
});
const pulling = ref(false);

const resolutionNotes = ref<Record<string, string>>({});
const mergedPayloadInputs = ref<Record<string, string>>({});

async function loadPage() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    conflicts.value = await operations.services.sync.listConflicts();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat daftar konflik sinkronisasi.",
    };
  } finally {
    loading.value = false;
  }
}

async function handleRegisterDevice() {
  if (!deviceForm.device_label.trim()) {
    toast.value = { type: "error", message: "Label perangkat wajib diisi." };
    return;
  }
  registeringDevice.value = true;
  try {
    const res = await operations.services.sync.registerDevice({
      device_label: deviceForm.device_label.trim(),
      platform: deviceForm.platform,
      device_public_id: generateUuid(),
    });
    registeredDeviceId.value = res.id;
    deviceForm.device_label = "";
    toast.value = {
      type: "success",
      message: `Perangkat terdaftar (ID: ${res.id.slice(0, 8)}...).`,
    };
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mendaftarkan perangkat.",
    };
  } finally {
    registeringDevice.value = false;
  }
}

async function handleResolve(
  conflict: SyncConflictRecord,
  resolution: ConflictResolution,
) {
  let mergedPayload: unknown = undefined;
  if (resolution === "merged") {
    const rawJson = mergedPayloadInputs.value[conflict.id] ?? "";
    try {
      mergedPayload = rawJson.trim() ? JSON.parse(rawJson) : {};
    } catch {
      toast.value = { type: "error", message: "Format JSON merged payload tidak valid." };
      return;
    }
  }

  try {
    await operations.services.sync.resolveConflict(conflict.id, {
      resolution,
      merged_payload: mergedPayload,
      notes: resolutionNotes.value[conflict.id]?.trim() || null,
    });
    toast.value = {
      type: "success",
      message: `Konflik diselesaikan dengan metode ${resolution}.`,
    };
    await loadPage();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menyelesaikan konflik sinkronisasi.",
    };
  }
}

async function handlePullChanges() {
  pulling.value = true;
  try {
    const res = await operations.services.sync.pullChanges({
      cursor: pullForm.cursor,
      limit: pullForm.limit,
    });
    pullEvents.value = res.events;
    pullLastCursor.value = res.next_cursor;
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menarik perubahan outbox.",
    };
  } finally {
    pulling.value = false;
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
          Sinkronisasi Offline &amp; Resolusi Konflik
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Registrasi perangkat lapangan, tarik perubahan outbox, dan selesaikan konflik sinkronisasi.
        </p>
      </div>
      <button
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
        @click="loadPage"
      >
        {{ loading ? "Memuat..." : "Muat Ulang Konflik" }}
      </button>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengelola Sinkronisasi Offline" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Register Device -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
          <h2 class="text-sm font-semibold text-white">Registrasi Perangkat Offline</h2>
          <form class="space-y-3" @submit.prevent="handleRegisterDevice">
            <div class="grid grid-cols-3 gap-3">
              <input
                v-model="deviceForm.device_label"
                type="text"
                required
                placeholder="Tablet Kandang A"
                class="col-span-2 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
              <select
                v-model="deviceForm.platform"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="android">Android</option>
                <option value="ios">iOS</option>
                <option value="web">Web</option>
              </select>
            </div>
            <button
              type="submit"
              :disabled="registeringDevice"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ registeringDevice ? "Mendaftarkan..." : "Daftarkan Perangkat" }}
            </button>
          </form>
          <p v-if="registeredDeviceId" class="text-xs text-emerald-300 font-mono">
            Device ID aktif: {{ registeredDeviceId }}
          </p>
        </section>

        <!-- Pull Outbox -->
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
          <h2 class="text-sm font-semibold text-white">Inspeksi Outbox Delta (Pull Changes)</h2>
          <form class="flex flex-wrap items-end gap-3" @submit.prevent="handlePullChanges">
            <div>
              <label class="mb-1 block text-xs text-slate-400">Since Cursor</label>
              <input
                v-model.number="pullForm.cursor"
                type="number"
                min="0"
                class="w-28 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <div>
              <label class="mb-1 block text-xs text-slate-400">Limit</label>
              <input
                v-model.number="pullForm.limit"
                type="number"
                min="1"
                max="200"
                class="w-24 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="pulling"
              class="rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700"
            >
              {{ pulling ? "Menarik..." : "Tarik Perubahan" }}
            </button>
          </form>
          <p class="text-xs text-slate-400">
            Cursor berikutnya: <strong class="text-white">{{ pullLastCursor }}</strong> ·
            Diterima: {{ pullEvents.length }} event.
          </p>
        </section>
      </div>

      <!-- Sync Conflicts List -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/60 p-6 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 class="text-sm font-semibold text-white">
              Antrean Konflik Sinkronisasi ({{ conflicts.length }})
            </h2>
            <p class="mt-0.5 text-xs text-slate-400">
              Untuk entitas ledger, keuangan, atau projection, backend dapat menolak opsi <code class="text-slate-300">client_wins</code> demi integritas append-only (ADR 003).
            </p>
          </div>
        </div>

        <div v-if="conflicts.length === 0" class="rounded-lg border border-slate-800 bg-slate-950/60 py-10 text-center text-xs text-slate-500">
          Tidak ada konflik sinkronisasi yang perlu ditinjau.
        </div>

        <div v-else class="space-y-4">
          <div
            v-for="c in conflicts"
            :key="c.id"
            class="rounded-xl border border-slate-800 bg-slate-950/60 p-5 space-y-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="text-xs">
                <span class="font-semibold text-white">{{ c.entity_type }}</span>
                <span class="ml-2 font-mono text-slate-400">{{ c.entity_id }}</span>
                <span class="ml-2 text-slate-500">({{ c.conflict_type }})</span>
              </div>
              <div class="flex items-center gap-2 text-xs">
                <span class="rounded bg-amber-950/60 px-2 py-0.5 text-[10px] font-semibold uppercase text-amber-300">
                  {{ c.resolution ?? "OPEN" }}
                </span>
                <span class="text-slate-400">{{ formatDateTime(c.created_at) }}</span>
              </div>
            </div>

            <div class="grid grid-cols-1 gap-3 lg:grid-cols-2 text-[11px]">
              <div>
                <div class="mb-1 text-slate-400">Snapshot Klien</div>
                <pre class="overflow-x-auto rounded border border-slate-800 bg-slate-900 p-2 text-slate-200">{{ JSON.stringify(c.client_snapshot, null, 2) }}</pre>
              </div>
              <div>
                <div class="mb-1 text-slate-400">Snapshot Server</div>
                <pre class="overflow-x-auto rounded border border-slate-800 bg-slate-900 p-2 text-slate-200">{{ JSON.stringify(c.server_snapshot, null, 2) }}</pre>
              </div>
            </div>

            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <input
                v-model="resolutionNotes[c.id]"
                type="text"
                placeholder="Catatan resolusi (opsional)"
                class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-slate-200"
              />
              <input
                v-model="mergedPayloadInputs[c.id]"
                type="text"
                placeholder='JSON merged_payload jika pilih Merged (contoh {"notes":"ok"})'
                class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-xs font-mono text-slate-200"
              />
            </div>

            <div class="flex flex-wrap gap-2">
              <button
                type="button"
                class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
                @click="handleResolve(c, 'server_wins')"
              >
                Gunakan Server (server_wins)
              </button>
              <button
                type="button"
                class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                @click="handleResolve(c, 'client_wins')"
              >
                Gunakan Klien (client_wins)
              </button>
              <button
                type="button"
                class="rounded-lg border border-amber-700/60 bg-amber-950/40 px-3 py-1.5 text-xs font-semibold text-amber-200 hover:bg-amber-900/50"
                @click="handleResolve(c, 'merged')"
              >
                Gabungkan (merged)
              </button>
            </div>
          </div>
        </div>
      </section>
    </template>
  </div>
</template>
