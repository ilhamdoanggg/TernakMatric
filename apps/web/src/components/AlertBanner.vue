<script setup lang="ts">
import type { UiToast } from "@/types/operations";

defineProps<{
  toast: UiToast | null;
}>();

const emit = defineEmits<{
  (e: "dismiss"): void;
}>();
</script>

<template>
  <div
    v-if="toast"
    role="status"
    class="mb-6 flex items-center justify-between gap-3 rounded-lg border px-4 py-3 text-xs font-medium"
    :class="
      toast.type === 'success'
        ? 'border-emerald-800 bg-emerald-950/70 text-emerald-200'
        : 'border-red-800 bg-red-950/70 text-red-200'
    "
  >
    <span>{{ toast.message }}</span>
    <button
      type="button"
      class="rounded px-2 py-0.5 text-[11px] hover:bg-black/20"
      @click="emit('dismiss')"
    >
      Tutup
    </button>
  </div>
</template>
