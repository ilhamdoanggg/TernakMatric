import type { OrganizationDto } from "@/types/auth";
import type { AuthState } from "./state";

export const ROLE_PERMISSION_MAP: Record<string, string[]> = {
  ORG_OWNER: [
    "org.manage",
    "farm.manage",
    "species.manage",
    "production.write",
    "feeding.write",
    "environment.write",
    "health.write",
    "finance.write",
    "analytics.read",
  ],
  ORG_ADMIN: [
    "org.manage",
    "farm.manage",
    "species.manage",
    "production.write",
    "feeding.write",
    "environment.write",
    "health.write",
    "finance.write",
    "analytics.read",
  ],
  FARM_MANAGER: [
    "farm.manage",
    "production.write",
    "feeding.write",
    "environment.write",
    "health.write",
    "analytics.read",
  ],
  FARM_OPERATOR: [
    "production.write",
    "feeding.write",
    "environment.write",
    "health.write",
  ],
  FINANCE_STAFF: ["finance.write", "analytics.read"],
  VIEWER: ["analytics.read"],
};

export function derivePermissionsForRoles(roles: string[]): string[] {
  const perms = new Set<string>();
  for (const role of roles) {
    for (const perm of ROLE_PERMISSION_MAP[role] ?? []) {
      perms.add(perm);
    }
  }
  return Array.from(perms);
}

export const authMutations = {
  setToken(state: AuthState, token: string | null) {
    state.token = token;
  },

  setRefreshToken(state: AuthState, refreshToken: string | null) {
    state.refreshToken = refreshToken;
  },

  setOrganizationId(state: AuthState, organizationId: string | null) {
    state.organizationId = organizationId;
  },

  setUserIdentity(
    state: AuthState,
    userId: string | null,
    email: string | null,
  ) {
    state.userId = userId;
    state.userEmail = email;
  },

  setOrganizations(state: AuthState, organizations: OrganizationDto[]) {
    state.organizations = organizations;
  },

  setRolesAndPermissions(state: AuthState, roles: string[]) {
    state.roles = roles;
    state.permissions = derivePermissionsForRoles(roles);
  },

  setHydrated(state: AuthState, hydrated: boolean) {
    state.hydrated = hydrated;
  },

  setLoadingSession(state: AuthState, loading: boolean) {
    state.loadingSession = loading;
  },

  setAuthError(state: AuthState, error: string | null) {
    state.authError = error;
  },

  clearSession(state: AuthState) {
    state.token = null;
    state.refreshToken = null;
    state.organizationId = null;
    state.userId = null;
    state.userEmail = null;
    state.organizations = [];
    state.roles = [];
    state.permissions = [];
    state.authError = null;
  },
};
