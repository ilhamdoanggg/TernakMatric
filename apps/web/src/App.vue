<script setup lang="ts">
import { onMounted } from "vue";
import { RouterView } from "vue-router";
import AppShell from "@/components/AppShell.vue";
import { useAuthStore, useOperationsStore } from "@/stores";

const auth = useAuthStore();
const operations = useOperationsStore();

onMounted(async () => {
  await auth.hydrateClientSession();
  await operations.refreshDashboard();
});
</script>

<template>
  <AppShell>
    <RouterView />
  </AppShell>
</template>
