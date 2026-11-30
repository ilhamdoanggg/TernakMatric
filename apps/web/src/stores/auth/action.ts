import { authService } from "@/services/authService";
import { authMutations } from "./mutation";
import type { AuthState } from "./state";
import type { LoginRequest, RegisterRequest } from "@/types/auth";

export function createAuthActions(state: AuthState) {
  function setSession(
    newToken: string | null,
    newOrgId: string | null,
    email?: string,
    newRefreshToken?: string | null,
  ) {
    authMutations.setToken(state, newToken);
    if (newRefreshToken !== undefined) {
      authMutations.setRefreshToken(state, newRefreshToken);
    }
    authMutations.setOrganizationId(state, newOrgId);
    if (email) {
      authMutations.setUserEmail(state, email);
    }
  }

  function clearSession() {
    authMutations.clearSession(state);
  }

  async function login(payload: LoginRequest) {
    const res = await authService.login(payload);
    setSession(res.access_token, state.organizationId, res.email, res.refresh_token);
    return res;
  }

  async function register(payload: RegisterRequest) {
    const res = await authService.register(payload);
    setSession(res.access_token, state.organizationId, res.email, res.refresh_token);
    return res;
  }

  async function refreshSession() {
    if (!state.refreshToken) {
      throw new Error("No refresh token available");
    }
    const res = await authService.refreshToken({
      refresh_token: state.refreshToken,
    });
    setSession(res.access_token, state.organizationId, res.email, res.refresh_token);
    return res;
  }

  return {
    setSession,
    clearSession,
    login,
    register,
    refreshSession,
  };
}
