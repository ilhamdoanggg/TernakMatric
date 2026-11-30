import { toRefs } from "vue";
import { logState } from "./state";
import { logMutations } from "./mutation";
import { createLogGetters } from "./getter";
import { createLogActions } from "./action";

export function useLogStore() {
  const getters = createLogGetters(logState);
  const actions = createLogActions(logState);

  return {
    state: logState,
    ...toRefs(logState),
    mutations: logMutations,
    ...getters,
    ...actions,
  };
}

export * from "./state";
export * from "./mutation";
export * from "./getter";
export * from "./action";
