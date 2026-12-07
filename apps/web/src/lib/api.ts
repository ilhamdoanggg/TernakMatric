import { TernakMatricApiClient } from "@ternakmatric/api-contracts";

interface GlobalWithProcess {
  process?: {
    env?: Record<string, string | undefined>;
  };
}

export type TokenProvider =
  | string
  | null
  | (() => Promise<string | null> | string | null);

function toProvider(
  valueOrProvider?: TokenProvider,
): () => Promise<string | null> | string | null {
  if (typeof valueOrProvider === "function") {
    return valueOrProvider;
  }
  return () => valueOrProvider ?? null;
}

export function resolveWebApiBaseUrl(baseUrlOverride?: string): string {
  const ssrUrl = import.meta.env.SSR
    ? (globalThis as GlobalWithProcess).process?.env?.API_INTERNAL_URL
    : undefined;
  return (
    baseUrlOverride ??
    ssrUrl ??
    import.meta.env.VITE_API_URL ??
    "http://localhost:8080"
  ).replace(/\/+$/, "");
}

export function createWebApiClient(
  tokenOrProvider?: TokenProvider,
  organizationIdOrProvider?: TokenProvider,
  baseUrlOverride?: string,
): TernakMatricApiClient {
  return new TernakMatricApiClient({
    baseUrl: resolveWebApiBaseUrl(baseUrlOverride),
    getToken: toProvider(tokenOrProvider),
    getOrganizationId: toProvider(organizationIdOrProvider),
  });
}
