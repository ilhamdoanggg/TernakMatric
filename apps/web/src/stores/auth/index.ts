import { toRefs } from "vue";
import { authState } from "./state";
import { authMutations } from "./mutation";
import { createAuthGetters } from "./getter";
import { createAuthActions } from "./action";

export function useAuthStore() {
  const getters = createAuthGetters(authState);
  const actions = createAuthActions(authState);

  return {
    state: authState,
    ...toRefs(authState),
    mutations: authMutations,
    ...getters,
    ...actions,
  };
}

export * from "./state";
export * from "./mutation";
export * from "./getter";
export * from "./action";
