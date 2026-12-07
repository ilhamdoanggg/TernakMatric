import { inject, reactive, type InjectionKey } from "vue";
import { createWebApiClient } from "@/lib/api";
import {
  AnalyticsService,
  AttachmentsService,
  AuthService,
  EnclosureService,
  FeedingService,
  FinanceService,
  LinkageService,
  LogService,
  NotificationsService,
  ProductionService,
  SpeciesService,
  SyncService,
  TenantService,
} from "@/services";
import { buildAuthStore, createInitialAuthState, type AuthStore } from "./auth";
import { buildLogStore, createInitialLogState, type LogStore } from "./log";
import {
  buildOperationsStore,
  createInitialOperationsState,
  type OperationsServices,
  type OperationsStore,
} from "./operations";

export interface WebStores {
  auth: AuthStore;
  log: LogStore;
  operations: OperationsStore;
  services: OperationsServices & { auth: AuthService };
}

export const WEB_STORES_KEY: InjectionKey<WebStores> = Symbol("TernakMatricWebStores");

export function createWebStores(): WebStores {
  const authState = reactive(createInitialAuthState());
  const logState = reactive(createInitialLogState());
  const operationsState = reactive(createInitialOperationsState());

  const getToken = () => authState.token;
  const getOrgId = () => authState.organizationId;
  const clientFactory = () => createWebApiClient(getToken, getOrgId);

  const authService = new AuthService(clientFactory);
  const logService = new LogService(getToken, getOrgId);
  const services: OperationsServices & { auth: AuthService } = {
    auth: authService,
    tenant: new TenantService(clientFactory),
    enclosure: new EnclosureService(clientFactory),
    species: new SpeciesService(clientFactory),
    production: new ProductionService(clientFactory),
    feeding: new FeedingService(clientFactory),
    finance: new FinanceService(clientFactory),
    sync: new SyncService(clientFactory),
    log: logService,
    analytics: new AnalyticsService(clientFactory),
    notifications: new NotificationsService(clientFactory),
    attachments: new AttachmentsService(clientFactory),
    linkage: new LinkageService(clientFactory),
  };

  const auth = buildAuthStore(authState, authService);
  const log = buildLogStore(logState, logService);
  const operations = buildOperationsStore(operationsState, authState, services);

  return {
    auth,
    log,
    operations,
    services,
  };
}

export function useWebStores(): WebStores {
  const provided = inject(WEB_STORES_KEY, null);
  return provided ?? createWebStores();
}
