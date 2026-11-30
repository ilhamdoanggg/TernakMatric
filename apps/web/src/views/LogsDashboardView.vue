<script setup lang="ts">
import { onMounted, onServerPrefetch, ref, watch } from "vue";
import { RouterLink } from "vue-router";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { useAuthStore, useLogStore } from "@/stores";
import type { SystemLogArchiveDto } from "@/types/logs";
import LiveLogTerminal from "@/features/logs/LiveLogTerminal.vue";
import LogArchiveList from "@/features/logs/LogArchiveList.vue";
import LogContentModal from "@/features/logs/LogContentModal.vue";

const authStore = useAuthStore();
const logStore = useLogStore();

const isModalOpen = ref(false);

function handleView(archive: SystemLogArchiveDto) {
  isModalOpen.value = true;
  logStore.selectArchive(archive);
}

function handleChangeLimit(limit: number, tail: boolean) {
  if (logStore.selectedArchive.value) {
    void logStore.fetchContent(logStore.selectedArchive.value.file_name, limit, tail);
  }
}

function closeModal() {
  isModalOpen.value = false;
  logStore.clearSelectedArchive();
}

async function loadLogsData() {
  await logStore.checkHealth();
  if (authStore.hasOrganization.value && authStore.canManageOrg.value) {
    await logStore.fetchArchives();
  }
}

onServerPrefetch(loadLogsData);

onMounted(() => {
  void loadLogsData();
});

watch(
  () => [authStore.token.value, authStore.organizationId.value, authStore.canManageOrg.value],
  ([tok, org, canManage]) => {
    if (tok && org && canManage) {
      void logStore.fetchArchives();
    }
  },
);
</script>

<template>
  <main class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <nav aria-label="Breadcrumb" class="flex items-center gap-2 text-xs text-slate-400">
        <RouterLink to="/" class="hover:text-emerald-400 transition-colors">
          Dashboard
        </RouterLink>
        <span>/</span>
        <span class="font-semibold text-slate-200">System Logs</span>
      </nav>

      <RouterLink
        to="/"
        class="rounded-lg border border-slate-800 bg-slate-900 px-3 py-1.5 text-xs font-semibold text-slate-300 hover:bg-slate-800 hover:text-white transition-colors"
      >
        &larr; Kembali ke Dashboard
      </RouterLink>
    </div>

    <header class="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
      <div>
        <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
          Operasional Sistem &amp; Audit Log
        </p>
        <h1 class="mt-1 text-3xl font-bold tracking-tight text-white">
          Pusat Log Sistem
        </h1>
        <p class="mt-2 max-w-3xl text-sm text-slate-400">
          Pemantauan real-time stream log server dan arsip database rolling harian berformat
          <code class="font-mono text-emerald-400">tanggal-bulan-tahun.log</code>.
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <span class="rounded-full border border-slate-800 bg-slate-900 px-3.5 py-1.5 text-xs text-slate-300">
          API /health:
          <strong :class="logStore.apiHealth.value?.status === 'ok' ? 'text-emerald-400' : 'text-slate-400'">
            {{ logStore.apiHealth.value?.status ?? "belum dicek" }}
          </strong>
        </span>
        <span class="rounded-full border border-slate-800 bg-slate-900 px-3.5 py-1.5 text-xs text-slate-300">
          Akses:
          <strong
            class="font-medium"
            :class="authStore.canManageOrg.value ? 'text-emerald-400' : 'text-amber-300'"
          >
            {{
              !authStore.isAuthenticated.value
                ? "Belum Masuk"
                : authStore.roles.value.length > 0
                  ? authStore.roles.value.join(", ")
                  : "Tanpa Role Admin"
            }}
          </strong>
        </span>
      </div>
    </header>

    <AuthRequiredBanner title="Masuk untuk Mengakses Pusat Log Sistem" />

    <div
      v-if="authStore.hasOrganization.value && !authStore.canManageOrg.value"
      class="rounded-xl border border-amber-800/60 bg-amber-950/30 p-5 text-xs text-amber-200"
    >
      Endpoint <code>/api/v1/system/logs*</code> membutuhkan izin <code>org.manage</code> (<code>ORG_OWNER</code> atau <code>ORG_ADMIN</code>).
    </div>

    <div
      v-if="logStore.notification.value"
      role="status"
      class="rounded-lg border px-4 py-3 text-xs font-medium"
      :class="logStore.notification.value.type === 'success' ? 'border-emerald-800 bg-emerald-950/80 text-emerald-300' : 'border-red-800 bg-red-950/80 text-red-300'"
    >
      {{ logStore.notification.value.message }}
    </div>

    <template v-if="authStore.hasOrganization.value && authStore.canManageOrg.value">
      <section>
        <div class="mb-3 flex items-center justify-between">
          <h2 class="text-sm font-bold uppercase tracking-wider text-slate-300">
            1. Aliran Log Realtime (Live Stream)
          </h2>
          <span class="text-xs text-slate-500">
            Server-Sent Events (SSE) via /api/v1/system/logs/stream
          </span>
        </div>

        <LiveLogTerminal />
      </section>

      <section>
        <div class="mb-3 flex items-center justify-between">
          <h2 class="text-sm font-bold uppercase tracking-wider text-slate-300">
            2. Daftar Arsip Berkas Log Harian
          </h2>
          <span class="text-xs text-slate-500">
            Tersimpan lokal &amp; tercatat otomatis di PostgreSQL
          </span>
        </div>

        <LogArchiveList
          :archives="logStore.archives.value"
          :loading="logStore.loadingArchives.value"
          :syncing="logStore.syncing.value"
          @view="handleView"
          @sync="logStore.syncLogs"
          @refresh="logStore.fetchArchives"
        />
      </section>
    </template>

    <LogContentModal
      :is-open="isModalOpen"
      :content="logStore.logContent.value"
      :loading="logStore.loadingContent.value"
      @close="closeModal"
      @change-limit="handleChangeLimit"
    />
  </main>
</template>
