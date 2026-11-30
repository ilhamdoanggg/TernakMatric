<script setup lang="ts">
import { RouterLink } from "vue-router";
import { useAuthStore } from "@/stores";

defineProps<{
  title?: string;
}>();

const auth = useAuthStore();
</script>

<template>
  <section
    v-if="!auth.isAuthenticated.value"
    class="rounded-xl border border-slate-800 bg-slate-900/70 p-8 text-center"
  >
    <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
      Sesi Diperlukan
    </p>
    <h2 class="mt-2 text-xl font-bold text-white">
      {{ title ?? "Masuk ke Akun TernakMatric Anda" }}
    </h2>
    <p class="mx-auto mt-2 max-w-xl text-sm text-slate-400">
      Data peternakan bersifat multi-tenant terisolasi (<code class="text-emerald-300">Authorization</code> &amp;
      <code class="text-emerald-300">X-Organization-Id</code>). Silakan masuk atau daftar akun baru untuk melihat dan mencatat data produksi nyata.
    </p>
    <div class="mt-6 flex flex-wrap items-center justify-center gap-3">
      <RouterLink
        to="/login"
        class="rounded-lg bg-emerald-600 px-5 py-2 text-sm font-semibold text-white hover:bg-emerald-500 transition-colors"
      >
        Masuk Sekarang
      </RouterLink>
      <RouterLink
        to="/register"
        class="rounded-lg border border-slate-700 bg-slate-800 px-5 py-2 text-sm font-semibold text-slate-200 hover:bg-slate-700 transition-colors"
      >
        Daftar Akun Baru
      </RouterLink>
    </div>
  </section>

  <section
    v-else-if="!auth.hasOrganization.value"
    class="rounded-xl border border-amber-800/50 bg-amber-950/20 p-8 text-center"
  >
    <p class="text-xs font-semibold uppercase tracking-widest text-amber-300">
      Organisasi Belum Dipilih
    </p>
    <h2 class="mt-2 text-xl font-bold text-white">
      Buat atau Pilih Organisasi Tenant
    </h2>
    <p class="mx-auto mt-2 max-w-xl text-sm text-slate-300">
      Akun <span class="font-semibold text-white">{{ auth.userEmail.value }}</span> belum tergabung ke organisasi aktif.
      Buat organisasi pertama Anda di halaman Farm &amp; Tim.
    </p>
    <div class="mt-6 flex justify-center">
      <RouterLink
        to="/farms"
        class="rounded-lg bg-emerald-600 px-5 py-2 text-sm font-semibold text-white hover:bg-emerald-500 transition-colors"
      >
        Buka Farm &amp; Organisasi
      </RouterLink>
    </div>
  </section>
</template>
