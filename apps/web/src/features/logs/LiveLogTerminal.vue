<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { useAuthStore, useLogStore } from "@/stores";
import type { LogLevel } from "@/types/logs";

const authStore = useAuthStore();
const logStore = useLogStore();
const terminalContainer = ref<HTMLElement | null>(null);

function scrollToBottom() {
  nextTick(() => {
    if (terminalContainer.value) {
      terminalContainer.value.scrollTop = terminalContainer.value.scrollHeight;
    }
  });
}

function handleSearchInput(event: Event) {
  const target = event.target as HTMLInputElement;
  logStore.setSearchFilter(target.value);
}

function handleLevelChange(event: Event) {
  const target = event.target as HTMLSelectElement;
  logStore.setSelectedLevel(target.value as LogLevel | "ALL");
}

watch(
  () => logStore.realtimeLines.value.length,
  () => {
    if (logStore.autoScroll.value) {
      scrollToBottom();
    }
  },
);

watch(
  () => [authStore.token.value, authStore.organizationId.value, authStore.canManageOrg.value],
  ([tok, org, canManage]) => {
    if (tok && org && canManage) {
      logStore.startRealtimeStream();
    } else {
      logStore.stopRealtimeStream();
    }
  },
);

onMounted(() => {
  if (
    authStore.isAuthenticated.value &&
    authStore.hasOrganization.value &&
    authStore.canManageOrg.value
  ) {
    logStore.startRealtimeStream();
  }
});

onUnmounted(() => {
  logStore.stopRealtimeStream();
});
</script>

<template>
  <div class="flex flex-col overflow-hidden rounded-xl border border-slate-800 bg-slate-900 shadow-xl">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 bg-slate-950/70 px-4 py-3">
      <div class="flex items-center gap-3">
        <div class="flex items-center gap-2">
          <span
            class="h-2.5 w-2.5 rounded-full"
            :class="{
              'bg-emerald-400 animate-pulse': logStore.connectionStatus.value === 'live',
              'bg-amber-400': logStore.connectionStatus.value === 'paused',
              'bg-sky-400 animate-ping': logStore.connectionStatus.value === 'connecting',
              'bg-slate-500': logStore.connectionStatus.value === 'disconnected'
            }"
          />
          <span class="text-xs font-semibold uppercase tracking-wider text-slate-300">
            Realtime Stream
          </span>
          <span
            class="rounded px-2 py-0.5 text-[10px] font-bold uppercase tracking-wider"
            :class="{
              'border border-emerald-800/40 bg-emerald-950 text-emerald-400': logStore.connectionStatus.value === 'live',
              'border border-amber-800/40 bg-amber-950 text-amber-300': logStore.connectionStatus.value === 'paused',
              'border border-sky-800/40 bg-sky-950 text-sky-300': logStore.connectionStatus.value === 'connecting',
              'bg-slate-800 text-slate-400': logStore.connectionStatus.value === 'disconnected'
            }"
          >
            {{ logStore.connectionStatus.value }}
          </span>
        </div>

        <span class="hidden text-xs text-slate-500 sm:inline">|</span>
        <span class="hidden text-xs text-slate-400 sm:inline">
          {{ logStore.filteredLines.value.length }} baris termuat (max 500)
        </span>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <label for="log-search-filter" class="sr-only">Cari teks log</label>
        <input
          id="log-search-filter"
          :value="logStore.searchFilter.value"
          type="text"
          placeholder="Cari teks log..."
          class="w-36 rounded-lg border border-slate-800 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 placeholder-slate-500 focus:border-emerald-500 focus:outline-none sm:w-44"
          @input="handleSearchInput"
        />

        <label for="log-level-filter" class="sr-only">Filter level log</label>
        <select
          id="log-level-filter"
          :value="logStore.selectedLevel.value"
          class="rounded-lg border border-slate-800 bg-slate-900 px-2.5 py-1 text-xs text-slate-200 focus:border-emerald-500 focus:outline-none"
          @change="handleLevelChange"
        >
          <option value="ALL">Semua Level</option>
          <option value="INFO">INFO</option>
          <option value="WARN">WARN</option>
          <option value="ERROR">ERROR</option>
          <option value="DEBUG">DEBUG</option>
        </select>

        <button
          type="button"
          class="rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors"
          :class="logStore.autoScroll.value ? 'border-emerald-700/50 bg-emerald-950/60 text-emerald-300' : 'border-slate-800 bg-slate-900 text-slate-400 hover:text-slate-200'"
          @click="logStore.setAutoScroll(!logStore.autoScroll.value)"
        >
          Auto-scroll: {{ logStore.autoScroll.value ? "ON" : "OFF" }}
        </button>

        <button
          type="button"
          class="rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-200 hover:bg-slate-700 transition-colors"
          @click="logStore.togglePause"
        >
          {{ logStore.connectionStatus.value === 'live' ? 'Jeda' : logStore.connectionStatus.value === 'paused' ? 'Lanjutkan' : 'Sambungkan' }}
        </button>

        <button
          type="button"
          class="rounded-lg border border-slate-800 bg-slate-900 px-2.5 py-1 text-xs font-medium text-slate-400 hover:bg-slate-800 hover:text-slate-200 transition-colors"
          @click="logStore.clearRealtimeLines"
        >
          Bersihkan
        </button>
      </div>
    </div>

    <div
      ref="terminalContainer"
      class="h-80 select-text overflow-y-auto bg-slate-950 p-4 font-mono text-xs leading-relaxed"
    >
      <div v-if="logStore.filteredLines.value.length === 0" class="flex h-full items-center justify-center text-slate-600">
        <span v-if="logStore.connectionStatus.value === 'connecting'">Menyambungkan ke aliran log realtime...</span>
        <span v-else-if="logStore.connectionStatus.value === 'live'">Menunggu aktivitas sistem terbaru...</span>
        <span v-else>Tidak ada baris log yang cocok dengan filter saat ini.</span>
      </div>

      <div v-else class="space-y-1">
        <div
          v-for="line in logStore.filteredLines.value"
          :key="line.id"
          class="flex items-start gap-2 rounded px-1 py-0.5 transition-colors hover:bg-slate-900/60"
        >
          <span
            class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-wider"
            :class="{
              'border border-emerald-800/50 bg-emerald-950 text-emerald-400': line.level === 'INFO',
              'border border-amber-800/50 bg-amber-950 text-amber-300': line.level === 'WARN',
              'border border-red-800/50 bg-red-950 text-red-400': line.level === 'ERROR',
              'border border-cyan-800/50 bg-cyan-950 text-cyan-300': line.level === 'DEBUG',
              'bg-slate-800 text-slate-400': line.level === 'OTHER'
            }"
          >
            {{ line.level }}
          </span>
          <span v-if="line.timestamp" class="shrink-0 text-[11px] text-slate-500">
            {{ line.timestamp }}
          </span>
          <span class="break-all whitespace-pre-wrap text-slate-200">
            {{ line.message }}
          </span>
        </div>
      </div>
    </div>
  </div>
</template>
