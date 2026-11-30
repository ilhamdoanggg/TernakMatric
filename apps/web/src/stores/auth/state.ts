import type { OrganizationDto } from "@/types/auth";

export interface AuthState {
  token: string | null;
  refreshToken: string | null;
  organizationId: string | null;
  userId: string | null;
  userEmail: string | null;
  organizations: OrganizationDto[];
  roles: string[];
  permissions: string[];
  hydrated: boolean;
  loadingSession: boolean;
  authError: string | null;
}

export function createInitialAuthState(): AuthState {
  return {
    token: null,
    refreshToken: null,
    organizationId: null,
    userId: null,
    userEmail: null,
    organizations: [],
    roles: [],
    permissions: [],
    hydrated: false,
    loadingSession: false,
    authError: null,
  };
}
