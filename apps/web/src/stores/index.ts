import { useWebStores } from "./context";

export function useAuthStore() {
  return useWebStores().auth;
}

export function useLogStore() {
  return useWebStores().log;
}

export function useOperationsStore() {
  return useWebStores().operations;
}

export * from "./context";
export * from "./auth";
export * from "./log";
export * from "./operations";
