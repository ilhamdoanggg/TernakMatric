import type { AuthState } from "./state";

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

  setUserEmail(state: AuthState, email: string | null) {
    state.userEmail = email;
  },

  setRoles(state: AuthState, roles: string[]) {
    state.roles = roles;
  },

  setPermissions(state: AuthState, permissions: string[]) {
    state.permissions = permissions;
  },

  clearSession(state: AuthState) {
    state.token = null;
    state.refreshToken = null;
    state.organizationId = null;
    state.userEmail = null;
  },
};
