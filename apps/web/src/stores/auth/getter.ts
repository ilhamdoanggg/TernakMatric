import { computed } from "vue";
import type { AuthState } from "./state";

export function createAuthGetters(state: AuthState) {
  const isAuthenticated = computed(() => Boolean(state.token));
  const canRefresh = computed(() => Boolean(state.refreshToken));

  const canManageOrg = computed(
    () =>
      state.roles.includes("ORG_OWNER") ||
      state.roles.includes("ORG_ADMIN") ||
      state.permissions.includes("org.manage"),
  );

  return {
    isAuthenticated,
    canRefresh,
    canManageOrg,
  };
}
