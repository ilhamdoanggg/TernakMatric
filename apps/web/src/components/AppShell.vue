<script setup lang="ts">
import { ref } from "vue";
import { RouterLink, useRoute, useRouter } from "vue-router";
import { useAuthStore, useOperationsStore } from "@/stores";

const route = useRoute();
const router = useRouter();
const auth = useAuthStore();
const operations = useOperationsStore();
const mobileMenuOpen = ref(false);

const navItems = [
  { to: "/", label: "Dashboard" },
  { to: "/analytics", label: "Analitik" },
  { to: "/batches", label: "Batch & Siklus" },
  { to: "/enclosures", label: "Kandang & IoT" },
  { to: "/species", label: "Spesies & Panduan" },
  { to: "/inventory", label: "Gudang & Pakan" },
  { to: "/finance", label: "Keuangan & Kas" },
  { to: "/supply-market", label: "Rantai Pasok" },
  { to: "/notifications", label: "Notifikasi" },
  { to: "/farms", label: "Farm & Tim" },
  { to: "/sync", label: "Offline Sync" },
  { to: "/logs", label: "System Logs" },
];

function isActive(to: string): boolean {
  if (to === "/") {
    return route.path === "/";
  }
  return route.path === to || route.path.startsWith(`${to}/`);
}

async function handleOrgChange(event: Event) {
  const target = event.target as HTMLSelectElement;
  if (!target.value) return;
  await auth.switchOrganization(target.value);
  await operations.refreshDashboard();
}

function handleLogout() {
  auth.clearSession();
  operations.clearDomainData();
  mobileMenuOpen.value = false;
  void router.push("/login");
}
</script>

<template>
  <div class="min-h-screen bg-slate-950 text-slate-100">
    <header class="sticky top-0 z-40 border-b border-slate-800/90 bg-slate-950/90 backdrop-blur">
      <div class="mx-auto flex max-w-7xl items-center justify-between gap-4 px-4 py-3 sm:px-6">
        <div class="flex items-center gap-3">
          <RouterLink
            to="/"
            class="flex items-center gap-2 text-sm font-bold tracking-tight text-white hover:text-emerald-300 transition-colors"
          >
            <span class="inline-flex h-7 w-7 items-center justify-center rounded-lg bg-emerald-500/20 border border-emerald-500/40 text-xs font-extrabold text-emerald-300">
              TM
            </span>
            <span>TernakMatric</span>
          </RouterLink>

          <span
            v-if="operations.apiHealth.value?.status === 'ok'"
            class="hidden md:inline-flex items-center gap-1 rounded-full border border-emerald-900 bg-emerald-950/50 px-2 py-0.5 text-[11px] font-medium text-emerald-300"
            title="Koneksi API backend terverifikasi"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-emerald-400"></span>
            API Online
          </span>
        </div>

        <div class="flex items-center gap-2 sm:gap-3">
          <template v-if="auth.isAuthenticated.value">
            <label for="active-org-select" class="sr-only">Organisasi Aktif</label>
            <select
              v-if="auth.organizations.value.length > 0"
              id="active-org-select"
              :value="auth.organizationId.value ?? ''"
              class="max-w-[180px] rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-slate-100 focus:border-emerald-500 focus:outline-none"
              @change="handleOrgChange"
            >
              <option
                v-for="org in auth.organizations.value"
                :key="org.id"
                :value="org.id"
              >
                {{ org.name }} ({{ org.default_currency }})
              </option>
            </select>
            <RouterLink
              v-else
              to="/farms"
              class="rounded-lg border border-amber-700/60 bg-amber-950/50 px-2.5 py-1.5 text-xs font-medium text-amber-200 hover:bg-amber-900/50"
            >
              + Buat Organisasi
            </RouterLink>

            <div class="hidden sm:flex flex-col items-end leading-tight">
              <span class="text-xs font-medium text-slate-200">
                {{ auth.userEmail.value ?? "Pengguna" }}
              </span>
              <span class="text-[11px] text-emerald-400">
                {{ auth.roles.value.length > 0 ? auth.roles.value.join(", ") : "Terautentikasi" }}
              </span>
            </div>

            <button
              type="button"
              class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs font-medium text-slate-300 hover:bg-slate-800 hover:text-white transition-colors"
              @click="handleLogout"
            >
              Keluar
            </button>
          </template>

          <template v-else>
            <RouterLink
              to="/login"
              class="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-800 transition-colors"
            >
              Masuk
            </RouterLink>
            <RouterLink
              to="/register"
              class="rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 transition-colors"
            >
              Daftar
            </RouterLink>
          </template>

          <button
            type="button"
            class="rounded-lg border border-slate-800 bg-slate-900 p-1.5 text-slate-300 lg:hidden"
            :aria-expanded="mobileMenuOpen"
            aria-label="Toggle navigasi"
            @click="mobileMenuOpen = !mobileMenuOpen"
          >
            <span class="text-xs font-semibold px-1">Menu</span>
          </button>
        </div>
      </div>

      <nav
        aria-label="Navigasi utama"
        class="border-t border-slate-900 bg-slate-950/70"
        :class="mobileMenuOpen ? 'block' : 'hidden lg:block'"
      >
        <div class="mx-auto flex max-w-7xl flex-col gap-1 px-4 py-2 lg:flex-row lg:flex-wrap lg:items-center sm:px-6">
          <RouterLink
            v-for="item in navItems"
            :key="item.to"
            :to="item.to"
            class="rounded-lg px-3 py-1.5 text-xs font-medium transition-colors"
            :class="
              isActive(item.to)
                ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-700/50'
                : 'text-slate-400 hover:bg-slate-900 hover:text-slate-100 border border-transparent'
            "
            @click="mobileMenuOpen = false"
          >
            {{ item.label }}
          </RouterLink>
        </div>
      </nav>
    </header>

    <div class="mx-auto max-w-7xl px-4 py-8 sm:px-6">
      <slot />
    </div>
  </div>
</template>
