import type { AuthService } from "@/services/authService";
import { authMutations } from "./mutation";
import type { AuthState } from "./state";
import type {
  AuthTokenResponse,
  CreateOrganizationRequest,
  LoginRequest,
  RegisterRequest,
} from "@/types/auth";

const SESSION_STORAGE_KEY = "ternakmatric.web.session.v1";

interface PersistedSession {
  token: string;
  refreshToken: string;
  organizationId: string | null;
  userId: string;
  userEmail: string;
}

function writeStoredSession(session: PersistedSession | null) {
  if (import.meta.env.SSR || typeof window === "undefined") {
    return;
  }
  try {
    if (!session) {
      window.localStorage.removeItem(SESSION_STORAGE_KEY);
    } else {
      window.localStorage.setItem(SESSION_STORAGE_KEY, JSON.stringify(session));
    }
  } catch {
    // Ignore storage quota or restricted context errors cleanly.
  }
}

function readStoredSession(): PersistedSession | null {
  if (import.meta.env.SSR || typeof window === "undefined") {
    return null;
  }
  try {
    const raw = window.localStorage.getItem(SESSION_STORAGE_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      "token" in parsed &&
      "refreshToken" in parsed &&
      "userId" in parsed &&
      "userEmail" in parsed &&
      typeof parsed.token === "string" &&
      typeof parsed.refreshToken === "string" &&
      typeof parsed.userId === "string" &&
      typeof parsed.userEmail === "string"
    ) {
      const orgId =
        "organizationId" in parsed && typeof parsed.organizationId === "string"
          ? parsed.organizationId
          : null;
      return {
        token: parsed.token,
        refreshToken: parsed.refreshToken,
        organizationId: orgId,
        userId: parsed.userId,
        userEmail: parsed.userEmail,
      };
    }
  } catch {
    // Corrupted local session is discarded cleanly.
  }
  return null;
}

export function createAuthActions(state: AuthState, authService: AuthService) {
  function syncStorageFromState() {
    if (state.token && state.refreshToken && state.userId && state.userEmail) {
      writeStoredSession({
        token: state.token,
        refreshToken: state.refreshToken,
        organizationId: state.organizationId,
        userId: state.userId,
        userEmail: state.userEmail,
      });
    } else {
      writeStoredSession(null);
    }
  }

  function applyTokenResponse(res: AuthTokenResponse, orgIdOverride?: string | null) {
    authMutations.setToken(state, res.access_token);
    authMutations.setRefreshToken(state, res.refresh_token);
    authMutations.setUserIdentity(state, res.user_id, res.email);
    if (orgIdOverride !== undefined) {
      authMutations.setOrganizationId(state, orgIdOverride);
    }
    syncStorageFromState();
  }

  async function resolveCurrentOrgRoles(organizationId: string) {
    try {
      const members = await authService.listMembers(organizationId);
      const current = members.find(
        (m) =>
          (state.userId && m.user_id === state.userId) ||
          (state.userEmail &&
            m.email.toLowerCase() === state.userEmail.toLowerCase()),
      );
      authMutations.setRolesAndPermissions(state, current?.role_codes ?? []);
    } catch {
      // Non-managers may not have permission or org might still be initializing.
      authMutations.setRolesAndPermissions(state, []);
    }
  }

  async function loadOrganizationsAndContext() {
    if (!state.token) {
      authMutations.setOrganizations(state, []);
      authMutations.setRolesAndPermissions(state, []);
      return;
    }

    const orgs = await authService.listOrganizations();
    authMutations.setOrganizations(state, orgs);

    const existingValid =
      state.organizationId && orgs.some((o) => o.id === state.organizationId)
        ? state.organizationId
        : null;
    const nextOrgId = existingValid ?? orgs[0]?.id ?? null;

    authMutations.setOrganizationId(state, nextOrgId);
    syncStorageFromState();

    if (nextOrgId) {
      await resolveCurrentOrgRoles(nextOrgId);
    } else {
      authMutations.setRolesAndPermissions(state, []);
    }
  }

  function setSession(
    newToken: string | null,
    newOrgId: string | null,
    email?: string,
    newRefreshToken?: string | null,
    userId?: string | null,
  ) {
    authMutations.setToken(state, newToken);
    if (newRefreshToken !== undefined) {
      authMutations.setRefreshToken(state, newRefreshToken);
    }
    authMutations.setOrganizationId(state, newOrgId);
    authMutations.setUserIdentity(
      state,
      userId ?? state.userId,
      email ?? state.userEmail,
    );
    syncStorageFromState();
  }

  function clearSession() {
    authMutations.clearSession(state);
    writeStoredSession(null);
  }

  async function login(payload: LoginRequest) {
    authMutations.setLoadingSession(state, true);
    authMutations.setAuthError(state, null);
    try {
      const res = await authService.login(payload);
      applyTokenResponse(res, state.organizationId);
      await loadOrganizationsAndContext();
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Login gagal";
      authMutations.setAuthError(state, msg);
      throw err;
    } finally {
      authMutations.setLoadingSession(state, false);
    }
  }

  async function register(payload: RegisterRequest) {
    authMutations.setLoadingSession(state, true);
    authMutations.setAuthError(state, null);
    try {
      const res = await authService.register(payload);
      applyTokenResponse(res, null);
      await loadOrganizationsAndContext();
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Registrasi gagal";
      authMutations.setAuthError(state, msg);
      throw err;
    } finally {
      authMutations.setLoadingSession(state, false);
    }
  }

  async function refreshSession() {
    if (!state.refreshToken) {
      throw new Error("No refresh token available");
    }
    const res = await authService.refreshToken({
      refresh_token: state.refreshToken,
    });
    applyTokenResponse(res, state.organizationId);
    await loadOrganizationsAndContext();
    return res;
  }

  async function switchOrganization(organizationId: string) {
    authMutations.setOrganizationId(state, organizationId);
    syncStorageFromState();
    await resolveCurrentOrgRoles(organizationId);
  }

  async function createAndSelectOrganization(payload: CreateOrganizationRequest) {
    const org = await authService.createOrganization(payload);
    await loadOrganizationsAndContext();
    await switchOrganization(org.id);
    return org;
  }

  async function hydrateClientSession() {
    if (import.meta.env.SSR || state.hydrated) {
      return;
    }
    const stored = readStoredSession();
    if (!stored) {
      authMutations.setHydrated(state, true);
      return;
    }
    authMutations.setLoadingSession(state, true);
    authMutations.setToken(state, stored.token);
    authMutations.setRefreshToken(state, stored.refreshToken);
    authMutations.setOrganizationId(state, stored.organizationId);
    authMutations.setUserIdentity(state, stored.userId, stored.userEmail);

    try {
      await loadOrganizationsAndContext();
    } catch {
      try {
        await refreshSession();
      } catch {
        clearSession();
      }
    } finally {
      authMutations.setHydrated(state, true);
      authMutations.setLoadingSession(state, false);
    }
  }

  return {
    setSession,
    clearSession,
    login,
    register,
    refreshSession,
    loadOrganizationsAndContext,
    switchOrganization,
    createAndSelectOrganization,
    hydrateClientSession,
  };
}
