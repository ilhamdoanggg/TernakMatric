import { reactive } from "vue";

export interface AuthState {
  token: string | null;
  refreshToken: string | null;
  organizationId: string | null;
  userEmail: string | null;
  roles: string[];
  permissions: string[];
}

export function createInitialAuthState(): AuthState {
  return {
    token: null,
    refreshToken: null,
    organizationId: null,
    userEmail: null,
    roles: ["ORG_ADMIN"], // default for dev/admin dashboard
    permissions: ["org.manage"],
  };
}

export const authState = reactive<AuthState>(createInitialAuthState());
