import type { TernakMatricApiClient } from "@ternakmatric/api-contracts";
import { createWebApiClient } from "@/lib/api";

export type ApiClientFactory = () => TernakMatricApiClient;

export function defaultApiClientFactory(
  getToken?: () => string | null,
  getOrgId?: () => string | null,
): ApiClientFactory {
  return () => createWebApiClient(getToken, getOrgId);
}
