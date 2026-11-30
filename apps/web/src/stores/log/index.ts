import { toRefs } from "vue";
import type { LogService } from "@/services/logService";
import { logMutations } from "./mutation";
import { createLogGetters } from "./getter";
import { createLogActions } from "./action";
import type { LogState } from "./state";

export function buildLogStore(state: LogState, logService: LogService) {
  const getters = createLogGetters(state);
  const actions = createLogActions(state, logService);

  return {
    state,
    ...toRefs(state),
    mutations: logMutations,
    ...getters,
    ...actions,
  };
}

export type LogStore = ReturnType<typeof buildLogStore>;

export * from "./state";
export * from "./mutation";
export * from "./getter";
export * from "./action";
