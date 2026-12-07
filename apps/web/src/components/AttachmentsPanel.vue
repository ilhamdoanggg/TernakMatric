<script setup lang="ts">
import { onMounted, reactive, ref, watch } from "vue";
import { formatDateTime, formatInteger } from "@/lib/format";
import { useAuthStore, useOperationsStore } from "@/stores";
import type { AttachmentDto, UiToast } from "@/types/operations";

const props = withDefaults(
  defineProps<{
    entityType: string;
    entityId: string;
    canWrite?: boolean;
    title?: string;
  }>(),
  {
    canWrite: true,
    title: "Lampiran Foto & Dokumen",
  },
);

const emit = defineEmits<{
  toast: [UiToast];
}>();

const auth = useAuthStore();
const operations = useOperationsStore();

const loading = ref(false);
const saving = ref(false);
const downloadingId = ref<string | null>(null);
const attachments = ref<AttachmentDto[]>([]);

const form = reactive({
  storage_driver: "local" as "local" | "external",
  file_name: "",
  content_type: "application/octet-stream",
  content_base64: "",
  external_url: "",
  notes: "",
});

async function loadAttachments() {
  if (!auth.hasOrganization.value || !props.entityId) {
    attachments.value = [];
    return;
  }
  loading.value = true;
  try {
    attachments.value = await operations.services.attachments.listAttachments({
      entity_type: props.entityType,
      entity_id: props.entityId,
      limit: 50,
    });
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat lampiran.",
    });
  } finally {
    loading.value = false;
  }
}

function handleFileSelect(event: Event) {
  if (import.meta.env.SSR) return;
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;

  form.file_name = file.name;
  form.content_type = file.type || "application/octet-stream";

  const reader = new FileReader();
  reader.onload = () => {
    const result = typeof reader.result === "string" ? reader.result : "";
    const commaIdx = result.indexOf(",");
    form.content_base64 = commaIdx >= 0 ? result.slice(commaIdx + 1) : result;
  };
  reader.readAsDataURL(file);
}

async function handleSubmit() {
  if (!form.file_name.trim()) {
    emit("toast", { type: "error", message: "Nama file wajib diisi." });
    return;
  }
  if (form.storage_driver === "external" && !form.external_url.trim()) {
    emit("toast", { type: "error", message: "URL eksternal wajib diisi untuk driver external." });
    return;
  }

  saving.value = true;
  try {
    await operations.services.attachments.createAttachment({
      entity_type: props.entityType,
      entity_id: props.entityId,
      file_name: form.file_name.trim(),
      content_type: form.content_type.trim() || "application/octet-stream",
      storage_driver: form.storage_driver,
      content_base64:
        form.storage_driver === "local" && form.content_base64
          ? form.content_base64
          : null,
      external_url:
        form.storage_driver === "external" ? form.external_url.trim() : null,
      notes: form.notes.trim() || null,
    });
    form.file_name = "";
    form.content_base64 = "";
    form.external_url = "";
    form.notes = "";
    emit("toast", { type: "success", message: "Lampiran tersimpan." });
    await loadAttachments();
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menyimpan lampiran.",
    });
  } finally {
    saving.value = false;
  }
}

async function handleDownload(att: AttachmentDto) {
  if (import.meta.env.SSR) return;
  if (att.storage_driver === "external" && att.external_url) {
    window.open(att.external_url, "_blank", "noopener,noreferrer");
    return;
  }
  downloadingId.value = att.id;
  try {
    const blob = await operations.services.attachments.getContentBlob(att.id);
    const objectUrl = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = objectUrl;
    anchor.download = att.file_name;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    URL.revokeObjectURL(objectUrl);
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mengunduh konten lampiran.",
    });
  } finally {
    downloadingId.value = null;
  }
}

async function handleDelete(attachmentId: string) {
  try {
    await operations.services.attachments.deleteAttachment(attachmentId);
    emit("toast", { type: "success", message: "Lampiran dihapus." });
    await loadAttachments();
  } catch (err) {
    emit("toast", {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal menghapus lampiran.",
    });
  }
}

onMounted(() => {
  void loadAttachments();
});

watch(
  () => [props.entityType, props.entityId],
  () => {
    void loadAttachments();
  },
);
</script>

<template>
  <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-5 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h3 class="text-sm font-semibold text-white">{{ title }}</h3>
        <p class="text-xs text-slate-400">
          Dukungan unggah biner lokal maupun tautan object storage eksternal.
        </p>
      </div>
      <button
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700 disabled:opacity-50"
        @click="loadAttachments"
      >
        {{ loading ? "Memuat..." : "Muat Ulang" }}
      </button>
    </div>

    <form
      v-if="canWrite"
      class="grid grid-cols-1 gap-3 rounded-lg border border-slate-800 bg-slate-950/60 p-4 sm:grid-cols-2 lg:grid-cols-4"
      @submit.prevent="handleSubmit"
    >
      <div>
        <label class="mb-1 block text-xs text-slate-400">Driver Penyimpanan</label>
        <select
          v-model="form.storage_driver"
          class="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
        >
          <option value="local">Lokal (Binary Upload)</option>
          <option value="external">Eksternal (URL S3/GCS/CDN)</option>
        </select>
      </div>

      <div v-if="form.storage_driver === 'local'">
        <label class="mb-1 block text-xs text-slate-400">Pilih File</label>
        <input
          type="file"
          class="w-full text-xs text-slate-300 file:mr-2 file:rounded-md file:border-0 file:bg-slate-800 file:px-2.5 file:py-1.5 file:text-xs file:font-semibold file:text-emerald-300 hover:file:bg-slate-700"
          @change="handleFileSelect"
        />
      </div>

      <div v-else>
        <label class="mb-1 block text-xs text-slate-400">URL Eksternal</label>
        <input
          v-model="form.external_url"
          type="url"
          placeholder="https://storage.contoh.id/foto-kolam.jpg"
          class="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
        />
      </div>

      <div>
        <label class="mb-1 block text-xs text-slate-400">Nama File</label>
        <input
          v-model="form.file_name"
          type="text"
          required
          placeholder="sertifikat-benih.pdf"
          class="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
        />
      </div>

      <div>
        <label class="mb-1 block text-xs text-slate-400">Catatan</label>
        <input
          v-model="form.notes"
          type="text"
          placeholder="opsional"
          class="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-2 text-xs text-slate-200"
        />
      </div>

      <div class="sm:col-span-2 lg:col-span-4 flex justify-end">
        <button
          type="submit"
          :disabled="saving"
          class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
        >
          {{ saving ? "Mengunggah..." : "Simpan Lampiran" }}
        </button>
      </div>
    </form>

    <div class="overflow-x-auto rounded-lg border border-slate-800">
      <table class="w-full text-left text-xs">
        <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
          <tr>
            <th class="px-3 py-2">Nama File</th>
            <th class="px-3 py-2">Tipe / Driver</th>
            <th class="px-3 py-2 text-right">Ukuran</th>
            <th class="px-3 py-2">Diunggah</th>
            <th class="px-3 py-2 text-right">Aksi</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-slate-800/70 text-slate-200">
          <tr v-if="attachments.length === 0">
            <td colspan="5" class="px-3 py-4 text-center text-slate-500">
              Belum ada lampiran untuk entitas ini.
            </td>
          </tr>
          <tr v-for="att in attachments" :key="att.id">
            <td class="px-3 py-2">
              <div class="font-medium text-white">{{ att.file_name }}</div>
              <div v-if="att.notes" class="text-[11px] text-slate-400">{{ att.notes }}</div>
            </td>
            <td class="px-3 py-2 text-slate-400">
              <span>{{ att.content_type }}</span>
              <span class="ml-1.5 rounded bg-slate-800 px-1.5 py-0.5 text-[10px] uppercase text-emerald-300">
                {{ att.storage_driver }}
              </span>
            </td>
            <td class="px-3 py-2 text-right tabular-nums">
              {{ formatInteger(att.byte_size) }} B
            </td>
            <td class="px-3 py-2 whitespace-nowrap text-slate-400">
              {{ formatDateTime(att.created_at) }}
            </td>
            <td class="px-3 py-2 text-right whitespace-nowrap space-x-2">
              <button
                type="button"
                :disabled="downloadingId === att.id"
                class="rounded border border-slate-700 bg-slate-800 px-2.5 py-1 text-[11px] font-medium text-emerald-300 hover:bg-slate-700 disabled:opacity-50"
                @click="handleDownload(att)"
              >
                {{ att.storage_driver === "external" ? "Buka URL" : "Unduh" }}
              </button>
              <button
                v-if="canWrite"
                type="button"
                class="rounded border border-red-900/70 bg-red-950/40 px-2.5 py-1 text-[11px] font-medium text-red-300 hover:bg-red-900/50"
                @click="handleDelete(att.id)"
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
