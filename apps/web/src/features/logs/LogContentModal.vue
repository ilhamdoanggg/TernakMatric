<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import type { SystemLogContentDto } from "@/types/logs";

const props = defineProps<{
  isOpen: boolean;
  content: SystemLogContentDto | null;
  loading: boolean;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "changeLimit", limit: number, tail: boolean): void;
}>();

const copied = ref(false);

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === "Escape" && props.isOpen) {
    emit("close");
  }
}

onMounted(() => {
  if (!import.meta.env.SSR) {
    window.addEventListener("keydown", handleKeyDown);
  }
});

onUnmounted(() => {
  if (!import.meta.env.SSR) {
    window.removeEventListener("keydown", handleKeyDown);
  }
});

function copyContent() {
  if (!props.content || import.meta.env.SSR) return;
  const text = props.content.lines.join("\n");
  if (typeof navigator !== "undefined" && navigator.clipboard) {
    navigator.clipboard.writeText(text).then(() => {
      copied.value = true;
      setTimeout(() => {
        copied.value = false;
      }, 2000);
    });
  }
}
</script>

<template>
  <div
    v-if="isOpen"
    role="dialog"
    aria-modal="true"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm"
    @click.self="emit('close')"
  >
    <div
      class="flex max-h-[90vh] w-full max-w-5xl flex-col rounded-xl border border-slate-800 bg-slate-900 shadow-2xl"
    >
      <div class="flex items-center justify-between border-b border-slate-800 px-6 py-4">
        <div>
          <div class="flex items-center gap-3">
            <h2 class="text-lg font-bold text-white">
              {{ content?.file_name ?? "Memuat Log..." }}
            </h2>
            <span
              v-if="content"
              class="rounded bg-slate-800 px-2.5 py-0.5 text-xs font-medium text-emerald-400"
            >
              {{ content.total_lines }} total baris
            </span>
          </div>
          <p v-if="content" class="mt-0.5 max-w-2xl truncate font-mono text-xs text-slate-400">
            {{ content.file_path }}
          </p>
        </div>

        <div class="flex items-center gap-2">
          <div class="flex items-center gap-1 rounded-lg border border-slate-800 bg-slate-950 p-1 text-xs">
            <button
              type="button"
              class="rounded px-2 py-1 text-slate-300 hover:text-white transition-colors"
              @click="emit('changeLimit', 200, true)"
            >
              Akhir 200
            </button>
            <button
              type="button"
              class="rounded px-2 py-1 text-slate-300 hover:text-white transition-colors"
              @click="emit('changeLimit', 500, true)"
            >
              Akhir 500
            </button>
            <button
              type="button"
              class="rounded px-2 py-1 text-slate-300 hover:text-white transition-colors"
              @click="emit('changeLimit', 1000, true)"
            >
              Akhir 1000
            </button>
          </div>

          <button
            type="button"
            class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 hover:bg-slate-700 transition-colors"
            @click="copyContent"
          >
            {{ copied ? "Tersalin!" : "Salin Log" }}
          </button>
          <button
            type="button"
            aria-label="Tutup modal"
            class="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white transition-colors"
            @click="emit('close')"
          >
            &times;
          </button>
        </div>
      </div>

      <div
        v-if="content?.is_truncated"
        class="flex items-center justify-between border-b border-amber-800/40 bg-amber-950/40 px-6 py-2 text-xs text-amber-300"
      >
        <span>
          Menampilkan {{ content.returned_lines }} baris terakhir dari total {{ content.total_lines }} baris.
        </span>
      </div>

      <div class="flex-1 overflow-auto bg-slate-950 p-4 font-mono text-xs">
        <div v-if="loading" class="py-12 text-center text-slate-400">
          Memuat isi berkas log...
        </div>
        <div v-else-if="!content?.lines || content.lines.length === 0" class="py-12 text-center text-slate-500">
          Berkas log kosong atau tidak ada data.
        </div>
        <div v-else class="space-y-0.5">
          <div
            v-for="(line, idx) in content.lines"
            :key="idx"
            class="flex items-start rounded px-1 py-0.5 transition-colors hover:bg-slate-900/60"
          >
            <span class="w-12 shrink-0 select-none pr-4 text-right font-mono text-[11px] text-slate-600">
              {{ idx + 1 }}
            </span>
            <span
              class="break-all whitespace-pre-wrap"
              :class="{
                'text-red-400': line.includes('ERROR'),
                'text-amber-300': line.includes('WARN'),
                'text-emerald-400': line.includes('INFO'),
                'text-cyan-300': line.includes('DEBUG'),
                'text-slate-300': !line.includes('ERROR') && !line.includes('WARN') && !line.includes('INFO') && !line.includes('DEBUG')
              }"
            >
              {{ line }}
            </span>
          </div>
        </div>
      </div>

      <div class="flex items-center justify-between border-t border-slate-800 px-6 py-3 text-xs text-slate-500">
        <span>Tekan tombol di luar atau Esc untuk menutup.</span>
        <button
          type="button"
          class="rounded-lg bg-slate-800 px-4 py-1.5 font-medium text-slate-200 hover:bg-slate-700 transition-colors"
          @click="emit('close')"
        >
          Tutup
        </button>
      </div>
    </div>
  </div>
</template>
