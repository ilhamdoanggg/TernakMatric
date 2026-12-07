import { computed } from "vue";
import type { AuthState } from "./state";

export function createAuthGetters(state: AuthState) {
  const isAuthenticated = computed(() => Boolean(state.token));
  const hasOrganization = computed(
    () => Boolean(state.token) && Boolean(state.organizationId),
  );
  const canRefresh = computed(() => Boolean(state.refreshToken));

  const activeOrganization = computed(
    () =>
      state.organizations.find((o) => o.id === state.organizationId) ?? null,
  );

  const hasPermission = (permission: string) =>
    state.roles.includes("ORG_OWNER") ||
    state.roles.includes("ORG_ADMIN") ||
    state.permissions.includes(permission);

  const canManageOrg = computed(() => hasPermission("org.manage"));
  const canReadAnalytics = computed(() => hasPermission("analytics.read"));

  return {
    isAuthenticated,
    hasOrganization,
    canRefresh,
    activeOrganization,
    hasPermission,
    canManageOrg,
    canReadAnalytics,
  };
}
