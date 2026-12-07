import { toRefs } from "vue";
import type { AuthService } from "@/services/authService";
import { authMutations } from "./mutation";
import { createAuthGetters } from "./getter";
import { createAuthActions } from "./action";
import type { AuthState } from "./state";

export function buildAuthStore(state: AuthState, authService: AuthService) {
  const getters = createAuthGetters(state);
  const actions = createAuthActions(state, authService);

  return {
    state,
    ...toRefs(state),
    mutations: authMutations,
    ...getters,
    ...actions,
  };
}

export type AuthStore = ReturnType<typeof buildAuthStore>;

export * from "./state";
export * from "./mutation";
export * from "./getter";
export * from "./action";
