<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { RouterLink, useRoute, useRouter } from "vue-router";
import AlertBanner from "@/components/AlertBanner.vue";
import { useAuthStore, useOperationsStore } from "@/stores";
import type { UiToast } from "@/types/operations";

const route = useRoute();
const router = useRouter();
const auth = useAuthStore();
const operations = useOperationsStore();

const isRegisterMode = computed(() => route.path === "/register");
const submitting = ref(false);
const toast = ref<UiToast | null>(null);
const needsOrganizationSetup = ref(false);

const credentials = reactive({
  display_name: "",
  email: "",
  password: "",
});

const orgForm = reactive({
  name: "",
  slug: "",
  timezone: "Asia/Jakarta",
  default_currency: "IDR",
});

function slugify(value: string): string {
  return value
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function handleOrgNameInput() {
  if (!orgForm.slug) {
    orgForm.slug = slugify(orgForm.name);
  }
}

async function handleAuthSubmit() {
  submitting.value = true;
  toast.value = null;
  try {
    if (isRegisterMode.value) {
      await auth.register({
        display_name: credentials.display_name,
        email: credentials.email,
        password: credentials.password,
      });
    } else {
      await auth.login({
        email: credentials.email,
        password: credentials.password,
      });
    }

    if (auth.organizations.value.length === 0) {
      needsOrganizationSetup.value = true;
      toast.value = {
        type: "success",
        message: "Akun terautentikasi. Buat organisasi pertama Anda untuk mulai mengelola farm.",
      };
      return;
    }

    await operations.refreshDashboard();
    await router.push("/");
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Autentikasi gagal",
    };
  } finally {
    submitting.value = false;
  }
}

async function handleCreateOrganization() {
  submitting.value = true;
  toast.value = null;
  try {
    await auth.createAndSelectOrganization({
      name: orgForm.name,
      slug: orgForm.slug || slugify(orgForm.name),
      timezone: orgForm.timezone || "Asia/Jakarta",
      default_currency: orgForm.default_currency || "IDR",
    });
    await operations.refreshDashboard();
    await router.push("/");
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat organisasi",
    };
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <main class="mx-auto max-w-lg py-8">
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <section
      v-if="needsOrganizationSetup || (auth.isAuthenticated.value && !auth.hasOrganization.value)"
      class="rounded-xl border border-slate-800 bg-slate-900/80 p-6 shadow-xl"
    >
      <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
        Onboarding Tenant
      </p>
      <h1 class="mt-1 text-2xl font-bold text-white">Buat Organisasi Baru</h1>
      <p class="mt-1 text-xs text-slate-400">
        Anda akan otomatis terdaftar sebagai <strong class="text-slate-200">ORG_OWNER</strong>.
      </p>

      <form class="mt-6 space-y-4" @submit.prevent="handleCreateOrganization">
        <div>
          <label for="org-name" class="block text-xs font-medium text-slate-300">
            Nama Organisasi / Peternakan
          </label>
          <input
            id="org-name"
            v-model="orgForm.name"
            type="text"
            required
            placeholder="Contoh: PT Mina Jaya Nusantara"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-emerald-500 focus:outline-none"
            @blur="handleOrgNameInput"
          />
        </div>

        <div>
          <label for="org-slug" class="block text-xs font-medium text-slate-300">
            Slug Unik
          </label>
          <input
            id="org-slug"
            v-model="orgForm.slug"
            type="text"
            required
            placeholder="mina-jaya-nusantara"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-white focus:border-emerald-500 focus:outline-none"
          />
        </div>

        <div class="grid gap-4 sm:grid-cols-2">
          <div>
            <label for="org-tz" class="block text-xs font-medium text-slate-300">
              Zona Waktu
            </label>
            <input
              id="org-tz"
              v-model="orgForm.timezone"
              type="text"
              class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-emerald-500 focus:outline-none"
            />
          </div>
          <div>
            <label for="org-currency" class="block text-xs font-medium text-slate-300">
              Mata Uang Default
            </label>
            <input
              id="org-currency"
              v-model="orgForm.default_currency"
              type="text"
              maxlength="3"
              class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm uppercase text-white focus:border-emerald-500 focus:outline-none"
            />
          </div>
        </div>

        <button
          type="submit"
          :disabled="submitting"
          class="w-full rounded-lg bg-emerald-600 px-4 py-2.5 text-sm font-semibold text-white hover:bg-emerald-500 disabled:opacity-50 transition-colors"
        >
          {{ submitting ? "Memproses..." : "Buat Organisasi & Masuk Dashboard" }}
        </button>
      </form>
    </section>

    <section
      v-else
      class="rounded-xl border border-slate-800 bg-slate-900/80 p-6 shadow-xl"
    >
      <p class="text-xs font-semibold uppercase tracking-widest text-emerald-400">
        TernakMatric SaaS Auth
      </p>
      <h1 class="mt-1 text-2xl font-bold text-white">
        {{ isRegisterMode ? "Daftar Akun Baru" : "Masuk ke Dashboard" }}
      </h1>
      <p class="mt-1 text-xs text-slate-400">
        {{
          isRegisterMode
            ? "Buat akun pengguna untuk mengelola farm atau bergabung ke organisasi."
            : "Autentikasi JWT dengan verifikasi keanggotaan organisasi dan RBAC backend."
        }}
      </p>

      <form class="mt-6 space-y-4" @submit.prevent="handleAuthSubmit">
        <div v-if="isRegisterMode">
          <label for="auth-display-name" class="block text-xs font-medium text-slate-300">
            Nama Lengkap
          </label>
          <input
            id="auth-display-name"
            v-model="credentials.display_name"
            type="text"
            required
            placeholder="Budi Santoso"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-emerald-500 focus:outline-none"
          />
        </div>

        <div>
          <label for="auth-email" class="block text-xs font-medium text-slate-300">
            Email
          </label>
          <input
            id="auth-email"
            v-model="credentials.email"
            type="email"
            required
            autocomplete="email"
            placeholder="operator@peternakan.id"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-emerald-500 focus:outline-none"
          />
        </div>

        <div>
          <label for="auth-password" class="block text-xs font-medium text-slate-300">
            Password
          </label>
          <input
            id="auth-password"
            v-model="credentials.password"
            type="password"
            required
            minlength="8"
            autocomplete="current-password"
            placeholder="Minimal 8 karakter"
            class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-white focus:border-emerald-500 focus:outline-none"
          />
        </div>

        <button
          type="submit"
          :disabled="submitting"
          class="w-full rounded-lg bg-emerald-600 px-4 py-2.5 text-sm font-semibold text-white hover:bg-emerald-500 disabled:opacity-50 transition-colors"
        >
          {{
            submitting
              ? "Memproses..."
              : isRegisterMode
                ? "Daftar Sekarang"
                : "Masuk"
          }}
        </button>
      </form>

      <div class="mt-5 border-t border-slate-800 pt-4 text-center text-xs text-slate-400">
        <template v-if="isRegisterMode">
          Sudah punya akun?
          <RouterLink to="/login" class="font-semibold text-emerald-400 hover:underline">
            Masuk di sini
          </RouterLink>
        </template>
        <template v-else>
          Belum punya akun?
          <RouterLink to="/register" class="font-semibold text-emerald-400 hover:underline">
            Daftar akun baru
          </RouterLink>
        </template>
      </div>
    </section>
  </main>
</template>
