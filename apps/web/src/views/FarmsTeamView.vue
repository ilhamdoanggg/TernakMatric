<script setup lang="ts">
import { computed, onMounted, onServerPrefetch, reactive, ref, watch } from "vue";
import AlertBanner from "@/components/AlertBanner.vue";
import AuthRequiredBanner from "@/components/AuthRequiredBanner.vue";
import { formatDateTime, toIsoUtcOrNow } from "@/lib/format";
import { useAuthStore, useOperationsStore, useWebStores } from "@/stores";
import type { MemberDto } from "@/types/auth";
import type {
  AuditLogDto,
  BiosecurityLogDto,
  FarmDto,
  UiToast,
} from "@/types/operations";

const auth = useAuthStore();
const operations = useOperationsStore();
const { services } = useWebStores();

const loading = ref(false);
const toast = ref<UiToast | null>(null);

const members = ref<MemberDto[]>([]);
const biosecurityLogs = ref<BiosecurityLogDto[]>([]);
const auditLogs = ref<AuditLogDto[]>([]);
const selectedFarmId = ref<string>("");

const canManageFarm = computed(() => auth.hasPermission("farm.manage"));
const canWriteHealth = computed(() => auth.hasPermission("health.write"));
const canManageOrg = computed(() => auth.canManageOrg.value);

const orgForm = reactive({
  name: "",
  slug: "",
  timezone: "Asia/Jakarta",
  default_currency: "IDR",
});
const savingOrg = ref(false);

const memberForm = reactive({
  user_email: "",
  role_code: "FARM_OPERATOR",
});
const savingMember = ref(false);

const farmForm = reactive({
  code: "",
  name: "",
  address: "",
});
const savingFarm = ref(false);

const bioForm = reactive({
  activity_type: "disinfection",
  performed_at: "",
  enclosure_id: "",
  agent_used: "",
  concentration: "",
  actor_name: "",
  passed: true,
  notes: "",
});
const savingBio = ref(false);

async function loadTenantSections() {
  if (!auth.hasOrganization.value || !auth.organizationId.value) return;
  loading.value = true;
  try {
    await operations.refreshGlobalAndTenantCatalogs();
    if (!selectedFarmId.value && operations.farms.value[0]) {
      selectedFarmId.value = operations.farms.value[0].id;
    }

    const [membersRes, auditRes] = await Promise.allSettled([
      canManageOrg.value
        ? services.auth.listMembers(auth.organizationId.value)
        : Promise.resolve([]),
      operations.services.tenant.listAuditLogs({ limit: 50 }),
    ]);
    members.value = membersRes.status === "fulfilled" ? membersRes.value : [];
    auditLogs.value = auditRes.status === "fulfilled" ? auditRes.value : [];
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memuat data organisasi & farm.",
    };
  } finally {
    loading.value = false;
  }
}

async function loadBiosecurity(farmId: string) {
  biosecurityLogs.value = [];
  if (!farmId || !auth.hasOrganization.value) return;
  try {
    biosecurityLogs.value =
      await operations.services.tenant.listBiosecurityLogs(farmId, { limit: 50 });
  } catch {
    biosecurityLogs.value = [];
  }
}

watch(selectedFarmId, (id) => {
  void loadBiosecurity(id);
});

async function handleCreateOrg() {
  if (!orgForm.name.trim() || !orgForm.slug.trim()) {
    toast.value = { type: "error", message: "Nama dan slug organisasi wajib diisi." };
    return;
  }
  savingOrg.value = true;
  try {
    const org = await auth.createAndSelectOrganization({
      name: orgForm.name.trim(),
      slug: orgForm.slug.trim().toLowerCase(),
      timezone: orgForm.timezone || "Asia/Jakarta",
      default_currency: orgForm.default_currency || "IDR",
    });
    orgForm.name = "";
    orgForm.slug = "";
    toast.value = {
      type: "success",
      message: `Organisasi ${org.name} aktif dipilih.`,
    };
    await loadTenantSections();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat organisasi.",
    };
  } finally {
    savingOrg.value = false;
  }
}

async function handleSwitchOrg(orgId: string) {
  await auth.switchOrganization(orgId);
  selectedFarmId.value = "";
  await loadTenantSections();
  toast.value = { type: "success", message: "Organisasi aktif berhasil diganti." };
}

async function handleInviteMember() {
  if (!auth.organizationId.value || !memberForm.user_email.trim()) {
    toast.value = { type: "error", message: "Email anggota wajib diisi." };
    return;
  }
  savingMember.value = true;
  try {
    await services.auth.addMember(auth.organizationId.value, {
      user_email: memberForm.user_email.trim(),
      role_code: memberForm.role_code,
    });
    memberForm.user_email = "";
    toast.value = { type: "success", message: "Anggota berhasil ditambahkan." };
    await loadTenantSections();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mengundang anggota.",
    };
  } finally {
    savingMember.value = false;
  }
}

async function handleCreateFarm() {
  if (!farmForm.code.trim() || !farmForm.name.trim()) {
    toast.value = { type: "error", message: "Kode dan nama farm wajib diisi." };
    return;
  }
  savingFarm.value = true;
  try {
    const created = await operations.services.tenant.createFarm({
      code: farmForm.code.trim(),
      name: farmForm.name.trim(),
      address: farmForm.address.trim() || null,
    });
    farmForm.code = "";
    farmForm.name = "";
    farmForm.address = "";
    selectedFarmId.value = created.id;
    toast.value = { type: "success", message: `Farm ${created.name} ditambahkan.` };
    await loadTenantSections();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal membuat farm.",
    };
  } finally {
    savingFarm.value = false;
  }
}

async function handleToggleFarmActive(farm: FarmDto) {
  const nextStatus = farm.status === "active" ? "inactive" : "active";
  try {
    await operations.services.tenant.updateFarm(farm.id, {
      status: nextStatus,
    });
    toast.value = { type: "success", message: `Status farm ${farm.name} diperbarui.` };
    await loadTenantSections();
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal memperbarui farm.",
    };
  }
}

async function handleRecordBiosecurity() {
  if (!selectedFarmId.value) {
    toast.value = { type: "error", message: "Pilih farm terlebih dahulu." };
    return;
  }
  savingBio.value = true;
  try {
    await operations.services.tenant.recordBiosecurityLog(selectedFarmId.value, {
      activity_type: bioForm.activity_type,
      performed_at: toIsoUtcOrNow(bioForm.performed_at),
      enclosure_id: bioForm.enclosure_id || null,
      agent_used: bioForm.agent_used.trim() || null,
      concentration: bioForm.concentration.trim() || null,
      actor_name: bioForm.actor_name.trim() || null,
      passed: bioForm.passed,
      notes: bioForm.notes.trim() || null,
    });
    bioForm.agent_used = "";
    bioForm.concentration = "";
    bioForm.actor_name = "";
    bioForm.notes = "";
    toast.value = { type: "success", message: "Log biosecurity tercatat." };
    await loadBiosecurity(selectedFarmId.value);
  } catch (err) {
    toast.value = {
      type: "error",
      message: err instanceof Error ? err.message : "Gagal mencatat log biosecurity.",
    };
  } finally {
    savingBio.value = false;
  }
}

onServerPrefetch(async () => {
  if (auth.hasOrganization.value) await loadTenantSections();
});

onMounted(() => {
  if (!bioForm.performed_at) {
    bioForm.performed_at = new Date().toISOString().slice(0, 16);
  }
  if (auth.hasOrganization.value) void loadTenantSections();
});

watch(
  () => [auth.token.value, auth.organizationId.value],
  ([tok, org]) => {
    if (tok && org) void loadTenantSections();
  },
);
</script>

<template>
  <div class="space-y-8">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold tracking-tight text-white">
          Organisasi, Farm, Tim &amp; Biosecurity
        </h1>
        <p class="mt-1 text-sm text-slate-400">
          Kelola organisasi multi-tenant, anggota RBAC, unit farm, biosecurity, dan audit trail.
        </p>
      </div>
      <button
        v-if="auth.hasOrganization.value"
        type="button"
        :disabled="loading"
        class="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
        @click="loadTenantSections"
      >
        {{ loading ? "Memuat..." : "Muat Ulang" }}
      </button>
    </div>

    <AuthRequiredBanner v-if="!auth.isAuthenticated.value" title="Masuk untuk Mengelola Organisasi &amp; Farm" />
    <AlertBanner :toast="toast" @dismiss="toast = null" />

    <template v-if="auth.isAuthenticated.value">
      <!-- Organizations & Members -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
          <h2 class="text-sm font-semibold text-white">
            Organisasi Tenant Anda ({{ auth.organizations.value.length }})
          </h2>
          <div class="space-y-2">
            <div
              v-for="org in auth.organizations.value"
              :key="org.id"
              class="flex items-center justify-between rounded-lg border px-4 py-2.5 text-xs"
              :class="
                auth.organizationId.value === org.id
                  ? 'border-emerald-600 bg-emerald-950/20 text-white'
                  : 'border-slate-800 bg-slate-950/60 text-slate-300'
              "
            >
              <div>
                <div class="font-semibold">{{ org.name }}</div>
                <div class="font-mono text-[11px] text-slate-400">
                  {{ org.slug }} · {{ org.default_currency }} · {{ org.timezone }}
                </div>
              </div>
              <button
                v-if="auth.organizationId.value !== org.id"
                type="button"
                class="rounded bg-slate-800 px-2.5 py-1 text-[11px] font-medium text-slate-200 hover:bg-slate-700"
                @click="handleSwitchOrg(org.id)"
              >
                Pilih Aktif
              </button>
              <span
                v-else
                class="rounded bg-emerald-950 px-2 py-0.5 text-[10px] font-semibold uppercase text-emerald-300"
              >
                Aktif
              </span>
            </div>
          </div>

          <form class="border-t border-slate-800 pt-4 space-y-3" @submit.prevent="handleCreateOrg">
            <div class="text-xs font-semibold text-slate-200">Buat Organisasi Baru</div>
            <div class="grid grid-cols-2 gap-3">
              <input
                v-model="orgForm.name"
                type="text"
                required
                placeholder="Nama PT / Peternakan"
                class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
              <input
                v-model="orgForm.slug"
                type="text"
                required
                placeholder="Slug (karya-tani)"
                class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <input
                v-model="orgForm.timezone"
                type="text"
                placeholder="Asia/Jakarta"
                class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
              <input
                v-model="orgForm.default_currency"
                type="text"
                maxlength="3"
                placeholder="IDR"
                class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
            </div>
            <button
              type="submit"
              :disabled="savingOrg"
              class="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              {{ savingOrg ? "Membuat..." : "Buat Organisasi" }}
            </button>
          </form>
        </section>

        <!-- RBAC Members -->
        <section
          v-if="auth.hasOrganization.value"
          class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4"
        >
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold text-white">Anggota &amp; Role RBAC</h2>
            <span class="text-xs text-slate-400">
              Role Anda: <strong class="text-emerald-300">{{ auth.roles.value.join(", ") || "VIEWER / Terbatas" }}</strong>
            </span>
          </div>

          <form
            v-if="canManageOrg"
            class="grid grid-cols-1 gap-2 sm:grid-cols-5"
            @submit.prevent="handleInviteMember"
          >
            <input
              v-model="memberForm.user_email"
              type="email"
              required
              placeholder="email@anggota.id"
              class="sm:col-span-2 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
            />
            <select
              v-model="memberForm.role_code"
              class="sm:col-span-2 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
            >
              <option value="ORG_ADMIN">ORG_ADMIN</option>
              <option value="FARM_MANAGER">FARM_MANAGER</option>
              <option value="FARM_OPERATOR">FARM_OPERATOR</option>
              <option value="FINANCE_STAFF">FINANCE_STAFF</option>
              <option value="VIEWER">VIEWER</option>
            </select>
            <button
              type="submit"
              :disabled="savingMember"
              class="rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
            >
              Undang
            </button>
          </form>

          <div class="overflow-x-auto rounded-lg border border-slate-800">
            <table class="w-full text-left text-xs">
              <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                <tr>
                  <th class="px-3 py-2">Pengguna</th>
                  <th class="px-3 py-2">Role</th>
                  <th class="px-3 py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/70 text-slate-200">
                <tr v-if="!canManageOrg">
                  <td colspan="3" class="px-3 py-4 text-center text-slate-500">
                    Daftar anggota hanya tampil untuk peran pengelola organisasi (<code class="text-slate-300">org.manage</code>).
                  </td>
                </tr>
                <tr v-else-if="members.length === 0">
                  <td colspan="3" class="px-3 py-4 text-center text-slate-500">
                    Belum ada anggota.
                  </td>
                </tr>
                <tr v-for="m in members" :key="m.id">
                  <td class="px-3 py-2">
                    <div class="font-medium text-white">{{ m.display_name }}</div>
                    <div class="text-[11px] text-slate-400">{{ m.email }}</div>
                  </td>
                  <td class="px-3 py-2">
                    <span class="rounded bg-slate-800 px-2 py-0.5 text-[10px] font-semibold">
                      {{ m.role_codes.join(", ") }}
                    </span>
                  </td>
                  <td class="px-3 py-2 uppercase text-emerald-300">{{ m.status }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <!-- Farms & Biosecurity -->
      <template v-if="auth.hasOrganization.value">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
          <section
            v-if="canManageFarm"
            class="rounded-xl border border-slate-800 bg-slate-900/70 p-6"
          >
            <h2 class="text-sm font-semibold text-white">Tambah Farm</h2>
            <form class="mt-4 space-y-3" @submit.prevent="handleCreateFarm">
              <div class="grid grid-cols-2 gap-3">
                <input
                  v-model="farmForm.code"
                  type="text"
                  required
                  placeholder="Kode (FRM-01)"
                  class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
                <input
                  v-model="farmForm.name"
                  type="text"
                  required
                  placeholder="Nama Farm"
                  class="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
                />
              </div>
              <input
                v-model="farmForm.address"
                type="text"
                placeholder="Alamat / Lokasi"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-200"
              />
              <button
                type="submit"
                :disabled="savingFarm"
                class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
              >
                {{ savingFarm ? "Menyimpan..." : "Simpan Farm" }}
              </button>
            </form>
          </section>

          <section
            class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60"
            :class="canManageFarm ? 'lg:col-span-2' : 'lg:col-span-3'"
          >
            <div class="border-b border-slate-800 px-5 py-3">
              <h2 class="text-sm font-semibold text-white">
                Daftar Farm ({{ operations.farms.value.length }})
              </h2>
            </div>
            <div class="overflow-x-auto">
              <table class="w-full text-left text-xs">
                <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                  <tr>
                    <th class="px-4 py-2.5">Farm</th>
                    <th class="px-4 py-2.5">Alamat</th>
                    <th class="px-4 py-2.5">Status</th>
                    <th class="px-4 py-2.5 text-right">Aksi</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70 text-slate-200">
                  <tr v-if="operations.farms.value.length === 0">
                    <td colspan="4" class="px-4 py-6 text-center text-slate-500">
                      Belum ada farm.
                    </td>
                  </tr>
                  <tr
                    v-for="f in operations.farms.value"
                    :key="f.id"
                    class="cursor-pointer hover:bg-slate-800/40"
                    :class="selectedFarmId === f.id ? 'bg-emerald-950/20' : ''"
                    @click="selectedFarmId = f.id"
                  >
                    <td class="px-4 py-2.5">
                      <div class="font-semibold text-white">{{ f.name }}</div>
                      <div class="font-mono text-[11px] text-slate-400">{{ f.code }}</div>
                    </td>
                    <td class="px-4 py-2.5 text-slate-400">{{ f.address ?? "—" }}</td>
                    <td class="px-4 py-2.5">
                      <span
                        class="rounded px-2 py-0.5 text-[10px] font-semibold uppercase"
                        :class="f.status === 'active' ? 'bg-emerald-950/60 text-emerald-300' : 'bg-slate-800 text-slate-400'"
                      >
                        {{ f.status }}
                      </span>
                    </td>
                    <td class="px-4 py-2.5 text-right">
                      <button
                        v-if="canManageFarm"
                        type="button"
                        class="rounded border border-slate-700 bg-slate-800 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
                        @click.stop="handleToggleFarmActive(f)"
                      >
                        {{ f.status === "active" ? "Nonaktifkan" : "Aktifkan" }}
                      </button>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>
        </div>

        <!-- Biosecurity & Audit Logs -->
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <section class="rounded-xl border border-slate-800 bg-slate-900/70 p-6 space-y-4">
            <div class="flex items-center justify-between">
              <h2 class="text-sm font-semibold text-white">Log Biosecurity Farm</h2>
              <select
                v-model="selectedFarmId"
                aria-label="Pilih Farm Biosecurity"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-200"
              >
                <option v-for="f in operations.farms.value" :key="f.id" :value="f.id">
                  {{ f.name }}
                </option>
              </select>
            </div>

            <form
              v-if="canWriteHealth && selectedFarmId"
              class="grid grid-cols-2 gap-3"
              @submit.prevent="handleRecordBiosecurity"
            >
              <select
                v-model="bioForm.activity_type"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              >
                <option value="disinfection">Desinfeksi</option>
                <option value="footbath">Footbath</option>
                <option value="quarantine">Karantina</option>
                <option value="visitor_entry">Kunjungan Tamu</option>
                <option value="vehicle_wash">Cuci Kendaraan</option>
                <option value="pest_control">Pengendalian Hama</option>
                <option value="equipment_sanitation">Sanitasi Alat</option>
                <option value="other">Lainnya</option>
              </select>
              <input
                v-model="bioForm.performed_at"
                type="datetime-local"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="bioForm.agent_used"
                type="text"
                placeholder="Bahan / disinfektan"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <input
                v-model="bioForm.actor_name"
                type="text"
                placeholder="Petugas"
                class="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-200"
              />
              <button
                type="submit"
                :disabled="savingBio"
                class="col-span-2 rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white hover:bg-emerald-500"
              >
                {{ savingBio ? "Menyimpan..." : "Catat Biosecurity" }}
              </button>
            </form>

            <div class="overflow-x-auto rounded-lg border border-slate-800 max-h-64">
              <table class="w-full text-left text-xs">
                <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                  <tr>
                    <th class="px-3 py-2">Waktu</th>
                    <th class="px-3 py-2">Aktivitas</th>
                    <th class="px-3 py-2">Bahan</th>
                    <th class="px-3 py-2">Status</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70 text-slate-200">
                  <tr v-if="biosecurityLogs.length === 0">
                    <td colspan="4" class="px-3 py-4 text-center text-slate-500">
                      Belum ada log biosecurity.
                    </td>
                  </tr>
                  <tr v-for="b in biosecurityLogs" :key="b.id">
                    <td class="px-3 py-2 whitespace-nowrap">{{ formatDateTime(b.performed_at) }}</td>
                    <td class="px-3 py-2 uppercase">{{ b.activity_type }}</td>
                    <td class="px-3 py-2 text-slate-300">{{ b.agent_used ?? "—" }}</td>
                    <td class="px-3 py-2">{{ b.passed === false ? "Gagal" : "Lulus" }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>

          <section class="overflow-hidden rounded-xl border border-slate-800 bg-slate-900/60">
            <div class="border-b border-slate-800 px-5 py-3">
              <h2 class="text-sm font-semibold text-white">
                Audit Trail Organisasi ({{ auditLogs.length }})
              </h2>
            </div>
            <div class="overflow-x-auto max-h-96">
              <table class="w-full text-left text-xs">
                <thead class="bg-slate-900/90 text-[11px] uppercase text-slate-400">
                  <tr>
                    <th class="px-4 py-2.5">Waktu</th>
                    <th class="px-4 py-2.5">Entitas</th>
                    <th class="px-4 py-2.5">Aksi</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70 text-slate-200">
                  <tr v-if="auditLogs.length === 0">
                    <td colspan="3" class="px-4 py-6 text-center text-slate-500">
                      Belum ada catatan audit.
                    </td>
                  </tr>
                  <tr v-for="a in auditLogs" :key="a.id">
                    <td class="px-4 py-2.5 whitespace-nowrap">{{ formatDateTime(a.occurred_at) }}</td>
                    <td class="px-4 py-2.5">
                      <span class="font-medium text-white">{{ a.entity_type }}</span>
                      <span v-if="a.entity_id" class="ml-1 font-mono text-[10px] text-slate-400">
                        {{ a.entity_id.slice(0, 8) }}
                      </span>
                    </td>
                    <td class="px-4 py-2.5 font-mono text-emerald-300">{{ a.action }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>
        </div>
      </template>
    </template>
  </div>
</template>
