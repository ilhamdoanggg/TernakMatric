import { computed, toRefs } from "vue";
import { sumDecimalStrings } from "@/lib/format";
import type {
  BatchDetailDto,
  BatchFinancialSummaryResponse,
  CalculationResultFcrSummary,
  DashboardBatchRow,
  EnclosureDto,
  EnvironmentMetricDto,
  ExpenseCategoryDto,
  FarmDto,
  FeedProductDto,
  HealthResponse,
  InventoryBalanceDto,
  OrganizationOverviewDto,
  ProductionSystemDto,
  SpeciesDto,
  UnitTypeDto,
  VaccinationScheduleDto,
  WarehouseDto,
} from "@/types";
import type {
  AnalyticsService,
  AttachmentsService,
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
import type { AuthState } from "../auth/state";

export interface OperationsServices {
  tenant: TenantService;
  enclosure: EnclosureService;
  species: SpeciesService;
  production: ProductionService;
  feeding: FeedingService;
  finance: FinanceService;
  sync: SyncService;
  log: LogService;
  analytics: AnalyticsService;
  notifications: NotificationsService;
  attachments: AttachmentsService;
  linkage: LinkageService;
}

export interface OperationsState {
  farms: FarmDto[];
  unitTypes: UnitTypeDto[];
  productionSystems: ProductionSystemDto[];
  enclosures: EnclosureDto[];
  species: SpeciesDto[];
  warehouses: WarehouseDto[];
  feedProducts: FeedProductDto[];
  expenseCategories: ExpenseCategoryDto[];
  environmentMetrics: EnvironmentMetricDto[];
  inventoryBalances: InventoryBalanceDto[];
  batchSummaries: BatchDetailDto[];
  fcrByBatch: Record<string, CalculationResultFcrSummary | null>;
  financialByBatch: Record<string, BatchFinancialSummaryResponse | null>;
  vaccinationsByBatch: Record<string, VaccinationScheduleDto[]>;
  analyticsOverview: OrganizationOverviewDto | null;
  unreadNotificationsCount: number;
  apiHealth: HealthResponse | null;
  loadingDashboard: boolean;
  dashboardError: string | null;
}

export function createInitialOperationsState(): OperationsState {
  return {
    farms: [],
    unitTypes: [],
    productionSystems: [],
    enclosures: [],
    species: [],
    warehouses: [],
    feedProducts: [],
    expenseCategories: [],
    environmentMetrics: [],
    inventoryBalances: [],
    batchSummaries: [],
    fcrByBatch: {},
    financialByBatch: {},
    vaccinationsByBatch: {},
    analyticsOverview: null,
    unreadNotificationsCount: 0,
    apiHealth: null,
    loadingDashboard: false,
    dashboardError: null,
  };
}

export function buildOperationsStore(
  state: OperationsState,
  authState: AuthState,
  services: OperationsServices,
) {
  const activeBatches = computed(() =>
    state.batchSummaries.filter(
      (b) => b.status === "active" || b.status === "harvesting",
    ),
  );

  const totalAlivePopulation = computed(() =>
    state.batchSummaries
      .filter((b) => b.status === "active" || b.status === "harvesting")
      .reduce((acc, b) => acc + b.current_population, 0),
  );

  const totalEstimatedBiomassKg = computed(() =>
    sumDecimalStrings(
      activeBatches.value.map((b) => b.estimated_biomass?.value ?? null),
      3,
    ),
  );

  const totalInventoryKg = computed(() =>
    sumDecimalStrings(
      state.inventoryBalances.map((b) => b.quantity),
      3,
    ),
  );

  const dueVaccinationsCount = computed(() => {
    let count = 0;
    for (const rows of Object.values(state.vaccinationsByBatch)) {
      for (const item of rows) {
        if (item.status === "overdue" || item.status === "scheduled") {
          count += 1;
        }
      }
    }
    return count;
  });

  const overdueVaccinationsCount = computed(() => {
    let count = 0;
    for (const rows of Object.values(state.vaccinationsByBatch)) {
      for (const item of rows) {
        if (item.status === "overdue") {
          count += 1;
        }
      }
    }
    return count;
  });

  const dashboardRows = computed<DashboardBatchRow[]>(() => {
    const speciesById = new Map(state.species.map((s) => [s.id, s]));
    const enclosureById = new Map(state.enclosures.map((e) => [e.id, e]));

    return state.batchSummaries.map((batch) => {
      const sp = speciesById.get(batch.species_id);
      const enc = batch.active_enclosure_id
        ? enclosureById.get(batch.active_enclosure_id)
        : undefined;

      return {
        batch,
        species: sp,
        enclosure: enc,
        speciesName: sp
          ? sp.scientific_name
            ? `${sp.common_name} (${sp.scientific_name})`
            : sp.common_name
          : batch.species_id.slice(0, 8),
        speciesCategory: sp?.category ?? "other",
        enclosureName: enc ? `${enc.name} (${enc.code})` : "Belum ditempatkan",
        fcr: state.fcrByBatch[batch.id] ?? null,
        financialSummary: state.financialByBatch[batch.id] ?? null,
      };
    });
  });

  function clearDomainData() {
    state.farms = [];
    state.enclosures = [];
    state.warehouses = [];
    state.feedProducts = [];
    state.inventoryBalances = [];
    state.batchSummaries = [];
    state.fcrByBatch = {};
    state.financialByBatch = {};
    state.vaccinationsByBatch = {};
    state.analyticsOverview = null;
    state.unreadNotificationsCount = 0;
    state.dashboardError = null;
  }

  async function refreshDashboard() {
    try {
      state.apiHealth = await services.log.health();
    } catch {
      state.apiHealth = null;
    }

    if (!authState.token || !authState.organizationId) {
      clearDomainData();
      return;
    }

    state.loadingDashboard = true;
    state.dashboardError = null;

    try {
      const [
        summariesRes,
        speciesRes,
        enclosuresRes,
        farmsRes,
        balancesRes,
        warehousesRes,
        feedProductsRes,
        overviewRes,
        notifRes,
      ] = await Promise.allSettled([
        services.production.listBatchSummaries({ limit: 100 }),
        services.species.listSpecies(),
        services.enclosure.listEnclosures(),
        services.tenant.listFarms(),
        services.feeding.listInventoryBalances({ limit: 200 }),
        services.feeding.listWarehouses(),
        services.feeding.listFeedProducts(),
        services.analytics.getOverview(),
        services.notifications.listNotifications({ limit: 1 }),
      ]);

      if (summariesRes.status === "fulfilled") {
        state.batchSummaries = summariesRes.value;
      } else {
        state.dashboardError =
          summariesRes.reason instanceof Error
            ? summariesRes.reason.message
            : "Gagal memuat ringkasan batch";
      }

      if (speciesRes.status === "fulfilled") state.species = speciesRes.value;
      if (enclosuresRes.status === "fulfilled")
        state.enclosures = enclosuresRes.value;
      if (farmsRes.status === "fulfilled") state.farms = farmsRes.value;
      if (balancesRes.status === "fulfilled")
        state.inventoryBalances = balancesRes.value;
      if (warehousesRes.status === "fulfilled")
        state.warehouses = warehousesRes.value;
      if (feedProductsRes.status === "fulfilled")
        state.feedProducts = feedProductsRes.value;
      if (overviewRes.status === "fulfilled") {
        state.analyticsOverview = overviewRes.value;
        state.unreadNotificationsCount = overviewRes.value.unread_notifications;
      } else if (notifRes.status === "fulfilled") {
        state.unreadNotificationsCount = notifRes.value.unread_count;
      }

      const targets = state.batchSummaries.slice(0, 15);
      const nextFcr: Record<string, CalculationResultFcrSummary | null> = {};
      const nextFin: Record<string, BatchFinancialSummaryResponse | null> = {};
      const nextVax: Record<string, VaccinationScheduleDto[]> = {};

      await Promise.all(
        targets.map(async (b) => {
          const [fcrRes, finRes, vaxRes] = await Promise.allSettled([
            services.feeding.getBatchFcr(b.id),
            services.finance.getBatchFinancialSummary(b.id),
            services.production.listVaccinations(b.id),
          ]);
          nextFcr[b.id] = fcrRes.status === "fulfilled" ? fcrRes.value : null;
          nextFin[b.id] = finRes.status === "fulfilled" ? finRes.value : null;
          nextVax[b.id] = vaxRes.status === "fulfilled" ? vaxRes.value : [];
        }),
      );

      state.fcrByBatch = nextFcr;
      state.financialByBatch = nextFin;
      state.vaccinationsByBatch = nextVax;
    } finally {
      state.loadingDashboard = false;
    }
  }

  async function refreshGlobalAndTenantCatalogs() {
    if (!authState.token || !authState.organizationId) {
      return;
    }
    const [
      farmsRes,
      unitTypesRes,
      systemsRes,
      enclosuresRes,
      speciesRes,
      warehousesRes,
      feedRes,
      categoriesRes,
      metricsRes,
      batchesRes,
    ] = await Promise.allSettled([
      services.tenant.listFarms(),
      services.enclosure.listUnitTypes(),
      services.enclosure.listProductionSystems(),
      services.enclosure.listEnclosures(),
      services.species.listSpecies(),
      services.feeding.listWarehouses(),
      services.feeding.listFeedProducts(),
      services.finance.listExpenseCategories(),
      services.enclosure.listEnvironmentMetrics(),
      services.production.listBatchSummaries({ limit: 200 }),
    ]);

    if (farmsRes.status === "fulfilled") state.farms = farmsRes.value;
    if (unitTypesRes.status === "fulfilled") state.unitTypes = unitTypesRes.value;
    if (systemsRes.status === "fulfilled")
      state.productionSystems = systemsRes.value;
    if (enclosuresRes.status === "fulfilled")
      state.enclosures = enclosuresRes.value;
    if (speciesRes.status === "fulfilled") state.species = speciesRes.value;
    if (warehousesRes.status === "fulfilled")
      state.warehouses = warehousesRes.value;
    if (feedRes.status === "fulfilled") state.feedProducts = feedRes.value;
    if (categoriesRes.status === "fulfilled")
      state.expenseCategories = categoriesRes.value;
    if (metricsRes.status === "fulfilled")
      state.environmentMetrics = metricsRes.value;
    if (batchesRes.status === "fulfilled")
      state.batchSummaries = batchesRes.value;
  }

  return {
    state,
    ...toRefs(state),
    services,
    activeBatches,
    totalAlivePopulation,
    totalEstimatedBiomassKg,
    totalInventoryKg,
    dueVaccinationsCount,
    overdueVaccinationsCount,
    dashboardRows,
    clearDomainData,
    refreshDashboard,
    refreshGlobalAndTenantCatalogs,
  };
}

export type OperationsStore = ReturnType<typeof buildOperationsStore>;
