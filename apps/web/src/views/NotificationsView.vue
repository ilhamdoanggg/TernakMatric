<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AttachmentsPanel from "@/components/AttachmentsPanel.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { formatDateTime } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type {
  NotificationDto,
  NotificationPreferenceDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const savingPref = ref(false);
const markingAll = ref(false);
const toast = ref<UiToast | null>(null);

const notifications = ref<NotificationDto[]>([]);
const unreadCount = ref(0);
const preferences = ref<NotificationPreferenceDto[]>([]);

const canManageOrg = computed(() => auth.hasPermission("org.manage"));
const activeOrgId = computed(() => auth.organizationId.value ?? "");

const filter = reactive({
  channel: "",
  severity: "",
  unread_only: false,
});

const prefForm = reactive({
  scope: "user" as "user" | "organization",
  channel: "whatsapp",
  destination: "",
  min_severity: "warning",
  enabled: true,
});

async function loadNotificationsData() {
  if (!auth.hasOrganization.value) return;
  loading.value = true;
  try {
    const [notifRes, prefRes] = await Promise.allSettled([
      operations.services.notifications.listNotifications({
        channel: filter.channel || undefined,
        severity: filter.severity || undefined,
        unread_only: filter.unread_only || undefined,
        limit: 100,
      }),
      operations.services.notifications.listPreferences(),
    ]);

    if (notifRes.status === "fulfilled") {
      notifications.value = notifRes.value.items;
      unreadCount.value = notifRes.value.unread_count;
      operations.state.unreadNotificationsCount = notifRes.value.unread_count;
    }
    if (prefRes.status === "fulfilled") {
      preferences.value = prefRes.value;
    }
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat notifikasi.",
    };
  } finally {
    loading.value = false;
  }
}

async function handleMarkRead(id: string) {
  try {
    await operations.services.notifications.markRead(id);
    await loadNotificationsData();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menandai dibaca.",
    };
  }
}

async function handleMarkAllRead() {
  markingAll.value = true;
  try {
    const res = await operations.services.notifications.markAllRead({
      channel: filter.channel || null,
    });
    toast.value = {
      type: "success",
      message: `${res.marked_count} notifikasi ditandai sudah dibaca.`,
    };
    await loadNotificationsData();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menandai seluruh notifikasi.",
    };
  } finally {
    markingAll.value = false;
  }
}

async function handleSavePreference() {
  savingPref.value = true;
  try {
    await operations.services.notifications.upsertPreference({
      channel: prefForm.channel,
      destination: prefForm.destination.trim() || null,
      enabled: prefForm.enabled,
      min_severity: prefForm.min_severity,
      scope: prefForm.scope,
    });
    toast.value = {
      type: "success",
      message: `Preferensi channel ${prefForm.channel} disimpan.`,
    };
    await loadNotificationsData();
  } catch (err) {
    toast.value = {
      type: "error",
      message:
        err instanceof Error ? err.message : "Gagal menyimpan preferensi notifikasi.",
    };
  } finally {
    savingPref.value = false;
  }
}

function severityBadgeClass(sev: string): string {
  switch (sev) {
    case "critical":
      return "border-red-800/80 bg-red-950/60 text-red-300";
    case "warning":
      return "border-amber-800/80 bg-amber-950/60 text-amber-300";
    default:
      return "border-sky-800/80 bg-sky-950/60 text-sky-300";
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadNotificationsData();
});

onMounted(() => {
  if (auth.hasOrganization.value) void loadNotificationsData();
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) void loadNotificationsData();
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Pusat Notifikasi, Preferensi &amp; Lampiran
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Pantau peringatan operasional real-time, kelola kanal Email/WhatsApp/Push/Webhook, serta dokumen organisasi.
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <span class="rounded-full border border-emerald-700/60 bg-emerald-950/60 px-3 py-1 text-xs font-semibold text-emerald-300">
          {{ unreadCount }} Belum Dibaca
        </span>
        <button
          type="button"
          :disabled="markingAll || unreadCount === 0"
          class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
          @click="handleMarkAllRead"
        >
          Tandai Semua Dibaca
        </button>
      </div>
    </div>

    <AuthRequiredBanner title="Masuk untuk Mengelola Notifikasi &amp; Lampiran" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.hasOrganization.value">
      <!-- Notification Filters & Inbox -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-sm font-semibold text-white">Kotak Masuk Peringatan</h2>
          <div class="flex flex-wrap items-center gap-2 text-xs">
            <select
              v-model="filter.channel"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-slate-200"
              @change="loadNotificationsData"
            >
              <option value="">Semua Channel</option>
              <option value="in_app">in_app</option>
              <option value="whatsapp">whatsapp</option>
              <option value="email">email</option>
              <option value="push">push</option>
              <option value="webhook">webhook</option>
            </select>
            <select
              v-model="filter.severity"
              class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-slate-200"
              @change="loadNotificationsData"
            >
              <option value="">Semua Severitas</option>
              <option value="critical">critical</option>
              <option value="warning">warning</option>
              <option value="info">info</option>
            </select>
            <label class="inline-flex items-center gap-1.5 text-slate-300">
              <input
                v-model="filter.unread_only"
                type="checkbox"
                class="rounded border-slate-700 bg-slate-950"
                @change="loadNotificationsData"
              />
              Belum dibaca saja
            </label>
          </div>
        </div>

        <div class="space-y-2">
          <div
            v-if="notifications.length === 0"
            class="rounded-lg border border-slate-800 bg-slate-950/50 p-6 text-center text-xs text-slate-500"
          >
            Belum ada notifikasi sesuai filter.
          </div>
          <article
            v-for="n in notifications"
            :key="n.id"
            class="rounded-lg border p-4 transition-colors"
            :class="
              n.read_at
                ? 'border-slate-800/80 bg-slate-950/40'
                : 'border-emerald-800/60 bg-slate-900'
            "
          >
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span
                    class="rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase"
                    :class="severityBadgeClass(n.severity)"
                  >
                    {{ n.severity }}
                  </span>
                  <span class="rounded bg-slate-800 px-2 py-0.5 text-[10px] uppercase text-slate-300">
                    {{ n.channel }} · {{ n.status }}
                  </span>
                  <span v-if="n.target_address" class="text-[11px] text-slate-400">
                    &rarr; {{ n.target_address }}
                  </span>
                </div>
                <h3 class="text-sm font-semibold text-white">{{ n.title }}</h3>
                <p class="text-xs text-slate-300">{{ n.message }}</p>
                <p v-if="n.last_error" class="text-[11px] text-amber-300">
                  Catatan kirim: {{ n.last_error }}
                </p>
              </div>
              <div class="flex flex-col items-end gap-2 text-right">
                <span class="text-[11px] text-slate-500 whitespace-nowrap">
                  {{ formatDateTime(n.created_at) }}
                </span>
                <button
                  v-if="!n.read_at"
                  type="button"
                  class="rounded border border-emerald-700/70 bg-emerald-950/60 px-2.5 py-1 text-[11px] font-semibold text-emerald-300 hover:bg-emerald-900/50"
                  @click="handleMarkRead(n.id)"
                >
                  Tandai Dibaca
                </button>
                <span v-else class="text-[11px] text-slate-500">Dibaca</span>
              </div>
            </div>
          </article>
        </div>
      </section>

      <!-- Channel Preferences -->
      <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
        <div>
          <h2 class="text-sm font-semibold text-white">
            Konfigurasi Kanal Eksternal (Email, WhatsApp, Push, Webhook)
          </h2>
          <p class="text-xs text-slate-400">
            Outbox worker mengirim peringatan ke endpoint gateway terkonfigurasi sesuai ambang severitas.
          </p>
        </div>

        <form
          class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5"
          @submit.prevent="handleSavePreference"
        >
          <div>
            <label class="mb-1 block text-xs text-slate-400">Cakupan</label>
            <select
              v-model="prefForm.scope"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="user">Akun Saya (Pribadi)</option>
              <option v-if="canManageOrg" value="organization">Default Organisasi</option>
            </select>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Kanal</label>
            <select
              v-model="prefForm.channel"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="in_app">in_app</option>
              <option value="whatsapp">whatsapp</option>
              <option value="email">email</option>
              <option value="push">push</option>
              <option value="webhook">webhook</option>
            </select>
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Alamat Tujuan / Nomor / URL</label>
            <input
              v-model="prefForm.destination"
              type="text"
              placeholder="+62812... atau email / URL"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            />
          </div>
          <div>
            <label class="mb-1 block text-xs text-slate-400">Severitas Minimum</label>
            <select
              v-model="prefForm.min_severity"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="info">info</option>
              <option value="warning">warning</option>
              <option value="critical">critical</option>
            </select>
          </div>
          <div class="flex items-end gap-3">
            <label class="inline-flex items-center gap-1.5 text-xs text-slate-200 pb-2">
              <input v-model="prefForm.enabled" type="checkbox" class="rounded border-slate-700 bg-slate-950" />
              Aktif
            </label>
            <button
              type="submit"
              :disabled="savingPref"
              class="ml-auto rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingPref ? "Menyimpan..." : "Simpan" }}
            </button>
          </div>
        </form>

        <div class="overflow-x-auto rounded-lg border border-slate-800">
          <table class="w-full text-left text-xs">
            <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
              <tr>
                <th class="px-3 py-2">Cakupan</th>
                <th class="px-3 py-2">Kanal</th>
                <th class="px-3 py-2">Tujuan</th>
                <th class="px-3 py-2">Min Severitas</th>
                <th class="px-3 py-2">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-slate-800/70 text-slate-200">
              <tr v-if="preferences.length === 0">
                <td colspan="5" class="px-3 py-4 text-center text-slate-500">
                  Belum ada konfigurasi kanal eksternal.
                </td>
              </tr>
              <tr v-for="p in preferences" :key="p.id">
                <td class="px-3 py-2 text-slate-400">
                  {{ p.user_id ? "Pengguna" : "Organisasi" }}
                </td>
                <td class="px-3 py-2 font-medium uppercase text-white">{{ p.channel }}</td>
                <td class="px-3 py-2 text-slate-300">{{ p.destination ?? "—" }}</td>
                <td class="px-3 py-2 uppercase">{{ p.min_severity }}</td>
                <td class="px-3 py-2">
                  <span
                    class="rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase"
                    :class="p.enabled ? 'bg-emerald-950 text-emerald-300' : 'bg-slate-800 text-slate-400'"
                  >
                    {{ p.enabled ? "Aktif" : "Nonaktif" }}
                  </span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <!-- Organization Level Documents -->
      <AttachmentsPanel
        v-if="activeOrgId"
        entity-type="organization"
        :entity-id="activeOrgId"
        :can-write="canManageOrg"
        title="Dokumen Legalitas &amp; SOP Organisasi"
        @toast="toast = $event"
      />
    </template>
  </div>
</template>
