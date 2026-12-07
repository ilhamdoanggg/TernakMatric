import type {
  components,
  operations,
  paths,
  webhooks,
} from "../generated/typescript/schema";

export type { components, operations, paths, webhooks };

export type Schemas = components["schemas"];

// Enums & primitive aliases
export type DeviceId = Schemas["DeviceId"];
export type SpeciesCategory = Schemas["SpeciesCategory"];
export type OutputType = Schemas["OutputType"];
export type MovementType = Schemas["MovementType"];
export type FcrMode = Schemas["FcrMode"];
export type SyncOperationType = Schemas["SyncOperationType"];
export type SyncStatus = Schemas["SyncStatus"];

// Calculation wrapper & results
export type AlertSeverity = Schemas["AlertSeverity"];
export type BreakEvenSimulation = Schemas["BreakEvenSimulation"];
export type CalculationAssumptions = Schemas["CalculationAssumptions"];
export type CalculationResultBatchPnlSummary =
  Schemas["CalculationResult_BatchPnlSummary"];
export type CalculationResultBreakEvenSimulation =
  Schemas["CalculationResult_BreakEvenSimulation"];
export type CalculationResultCapacityEvaluation =
  Schemas["CalculationResult_CapacityEvaluation"];
export type CalculationResultEscalationEvaluation =
  Schemas["CalculationResult_EscalationEvaluation"];
export type CalculationResultFcrSummary =
  Schemas["CalculationResult_FcrSummary"];
export type CalculationResultFeedStockProjection =
  Schemas["CalculationResult_FeedStockProjection"];
export type CalculationResultMeatHarvestForecast =
  Schemas["CalculationResult_MeatHarvestForecast"];
export type CalculationResultPopulationSummary =
  Schemas["CalculationResult_PopulationSummary"];
export type CalculationResultRationRequirement =
  Schemas["CalculationResult_RationRequirement"];
export type CalculationResultString = Schemas["CalculationResult_String"];
export type ConfidenceLevel = Schemas["ConfidenceLevel"];
export type EnvironmentAlertEvaluation = Schemas["EnvironmentAlertEvaluation"];
export type EscalationEvaluation = Schemas["EscalationEvaluation"];
export type EscalationLevel = Schemas["EscalationLevel"];
export type FeedStockProjection = Schemas["FeedStockProjection"];
export type FeedingRateBasis = Schemas["FeedingRateBasis"];
export type HarvestConfidenceBand = Schemas["HarvestConfidenceBand"];
export type MarginTargetPrice = Schemas["MarginTargetPrice"];
export type MortalitySpikeEvaluation = Schemas["MortalitySpikeEvaluation"];
export type PopulationSummary = Schemas["PopulationSummary"];
export type RationRequirement = Schemas["RationRequirement"];

export interface CalculationResult<T> {
  value: T;
  unit: string;
  formula_code: string;
  formula_version: number;
  parameter_version?: number | null;
  calculated_at: string;
  assumptions: CalculationAssumptions;
}

// System & Error
export type HealthResponse = Schemas["HealthResponse"];
export type ErrorEnvelope = Schemas["ErrorEnvelope"];
export type SystemLogArchiveDto = Schemas["SystemLogArchiveDto"];
export type SystemLogContentDto = Schemas["SystemLogContentDto"];
export type SyncLogsResponse = Schemas["SyncLogsResponse"];
export type ListLogsQuery = operations["list_system_logs"]["parameters"]["query"];
export type LogContentQuery = operations["get_system_log_content"]["parameters"]["query"];

// Tenant & Auth
export type RegisterRequest = Schemas["RegisterRequest"];
export type LoginRequest = Schemas["LoginRequest"];
export type LogoutRequest = Schemas["LogoutRequest"];
export type LogoutResponse = Schemas["LogoutResponse"];
export type RefreshTokenRequest = Schemas["RefreshTokenRequest"];
export type AcceptInviteRequest = Schemas["AcceptInviteRequest"];
export type AuthTokenResponse = Schemas["AuthTokenResponse"];
export type CreateOrganizationRequest = Schemas["CreateOrganizationRequest"];
export type OrganizationDto = Schemas["OrganizationDto"];
export type InviteMemberRequest = Schemas["InviteMemberRequest"];
export type MemberDto = Schemas["MemberDto"];
export type PlanDto = Schemas["PlanDto"];
export type UpsertPlanRequest = Schemas["UpsertPlanRequest"];
export type SubscriptionDto = Schemas["SubscriptionDto"];
export type AssignSubscriptionRequest = Schemas["AssignSubscriptionRequest"];
export type CreateFarmRequest = Schemas["CreateFarmRequest"];
export type UpdateFarmRequest = Schemas["UpdateFarmRequest"];
export type FarmDto = Schemas["FarmDto"];
export type AuditLogDto = Schemas["AuditLogDto"];

// Enclosure
export type UnitTypeDto = Schemas["UnitTypeDto"];
export type UpsertUnitTypeRequest = Schemas["UpsertUnitTypeRequest"];
export type ProductionSystemDto = Schemas["ProductionSystemDto"];
export type EnclosureGeometry = Schemas["EnclosureGeometry"];
export type CreateEnclosureRequest = Schemas["CreateEnclosureRequest"];
export type UpdateEnclosureRequest = Schemas["UpdateEnclosureRequest"];
export type EnclosureDto = Schemas["EnclosureDto"];
export type EnclosureActiveBatchDto = Schemas["EnclosureActiveBatchDto"];
export type EnclosureDetailDto = Schemas["EnclosureDetailDto"];
export type CalculateCapacityRequest = Schemas["CalculateCapacityRequest"];
export type CapacityEvaluation = Schemas["CapacityEvaluation"];

// Species
export type CreateSpeciesRequest = Schemas["CreateSpeciesRequest"];
export type SpeciesDto = Schemas["SpeciesDto"];
export type CreateGrowthStageRequest = Schemas["CreateGrowthStageRequest"];
export type GrowthStageDto = Schemas["GrowthStageDto"];
export type CreateProfileRequest = Schemas["CreateProfileRequest"];
export type SpeciesProfileDto = Schemas["SpeciesProfileDto"];
export type CreateFeedingGuidelineRequest =
  Schemas["CreateFeedingGuidelineRequest"];
export type UpdateFeedingGuidelineRequest =
  Schemas["UpdateFeedingGuidelineRequest"];
export type FeedingGuidelineDto = Schemas["FeedingGuidelineDto"];

// Production
export type CreateBatchRequest = Schemas["CreateBatchRequest"];
export type UpdateBatchRequest = Schemas["UpdateBatchRequest"];
export type TransferBatchRequest = Schemas["TransferBatchRequest"];
export type BatchUnitAssignmentDto = Schemas["BatchUnitAssignmentDto"];
export type TransferBatchResponse = Schemas["TransferBatchResponse"];
export type BatchDto = Schemas["BatchDto"];
export type BatchDetailDto = Schemas["BatchDetailDto"];
export type HarvestForecastRequest = Schemas["HarvestForecastRequest"];
export type HarvestScheduleWindow = Schemas["HarvestScheduleWindow"];
export type MeatHarvestForecast = Schemas["MeatHarvestForecast"];
export type BatchHarvestForecastResponse =
  Schemas["BatchHarvestForecastResponse"];
export type StockMovementDto = Schemas["StockMovementDto"];
export type StockMovementRequest = Schemas["StockMovementRequest"];
export type ReverseStockMovementRequest =
  Schemas["ReverseStockMovementRequest"];
export type StockMovementResponse = Schemas["StockMovementResponse"];
export type RegisterTagRequest = Schemas["RegisterTagRequest"];
export type UpdateIndividualTagRequest = Schemas["UpdateIndividualTagRequest"];
export type IndividualTagDto = Schemas["IndividualTagDto"];
export type GrowthSampleDto = Schemas["GrowthSampleDto"];
export type CreateGrowthSampleRequest = Schemas["CreateGrowthSampleRequest"];
export type GrowthSampleResponse = Schemas["GrowthSampleResponse"];
export type ProductionOutputDto = Schemas["ProductionOutputDto"];
export type CreateOutputRequest = Schemas["CreateOutputRequest"];
export type OutputResponse = Schemas["OutputResponse"];

// Feeding & Inventory
export type CreateWarehouseRequest = Schemas["CreateWarehouseRequest"];
export type WarehouseDto = Schemas["WarehouseDto"];
export type CreateFeedProductRequest = Schemas["CreateFeedProductRequest"];
export type FeedProductDto = Schemas["FeedProductDto"];
export type FeedUnitConversionDto = Schemas["FeedUnitConversionDto"];
export type CreateFeedUnitConversionRequest =
  Schemas["CreateFeedUnitConversionRequest"];
export type UpdateFeedUnitConversionRequest =
  Schemas["UpdateFeedUnitConversionRequest"];
export type InventoryBalanceDto = Schemas["InventoryBalanceDto"];
export type InventoryLineInput = Schemas["InventoryLineInput"];
export type CreateInventoryTxRequest = Schemas["CreateInventoryTxRequest"];
export type ReverseInventoryTxRequest = Schemas["ReverseInventoryTxRequest"];
export type InventoryTransactionLineDto =
  Schemas["InventoryTransactionLineDto"];
export type InventoryTransactionDto = Schemas["InventoryTransactionDto"];
export type InventoryTxResponse = Schemas["InventoryTxResponse"];
export type RecordFeedingRequest = Schemas["RecordFeedingRequest"];
export type FeedingRecordDto = Schemas["FeedingRecordDto"];
export type FeedingRecordResponse = Schemas["FeedingRecordResponse"];
export type FeedingVarianceDto = Schemas["FeedingVarianceDto"];
export type FcrSummary = Schemas["FcrSummary"];

// Environment
export type EnvironmentMetricDto = Schemas["EnvironmentMetricDto"];
export type EnvironmentReadingDto = Schemas["EnvironmentReadingDto"];
export type CreateReadingRequest = Schemas["CreateReadingRequest"];
export type IotIngestRequest = Schemas["IotIngestRequest"];
export type RegisterIotDeviceRequest = Schemas["RegisterIotDeviceRequest"];
export type RegisterIotDeviceResponse = Schemas["RegisterIotDeviceResponse"];

// Health & Biosecurity
export type CreateVaccinationScheduleRequest =
  Schemas["CreateVaccinationScheduleRequest"];
export type UpdateVaccinationStatusRequest =
  Schemas["UpdateVaccinationStatusRequest"];
export type VaccinationScheduleDto = Schemas["VaccinationScheduleDto"];
export type CreateHealthRecordRequest = Schemas["CreateHealthRecordRequest"];
export type HealthRecordDto = Schemas["HealthRecordDto"];
export type MortalityRecordDto = Schemas["MortalityRecordDto"];
export type RecordMortalityRequest = Schemas["RecordMortalityRequest"];
export type MortalityResponse = Schemas["MortalityResponse"];
export type CreateBiosecurityLogRequest =
  Schemas["CreateBiosecurityLogRequest"];
export type BiosecurityLogDto = Schemas["BiosecurityLogDto"];

// Finance & Operational Accounts
export type ExpenseCategoryDto = Schemas["ExpenseCategoryDto"];
export type CreateExpenseCategoryRequest =
  Schemas["CreateExpenseCategoryRequest"];
export type CreateExpenseRequest = Schemas["CreateExpenseRequest"];
export type ExpenseDto = Schemas["ExpenseDto"];
export type SaleItemInput = Schemas["SaleItemInput"];
export type SaleItemDto = Schemas["SaleItemDto"];
export type SaleDto = Schemas["SaleDto"];
export type CreateSaleRequest = Schemas["CreateSaleRequest"];
export type SaleResponse = Schemas["SaleResponse"];
export type CostBreakdown = Schemas["CostBreakdown"];
export type BatchPnlSummary = Schemas["BatchPnlSummary"];
export type BatchFinancialSummaryResponse =
  Schemas["BatchFinancialSummaryResponse"];
export type FinancialAccountDto = Schemas["FinancialAccountDto"];
export type CreateFinancialAccountRequest =
  Schemas["CreateFinancialAccountRequest"];
export type UpdateFinancialAccountRequest =
  Schemas["UpdateFinancialAccountRequest"];
export type FinancialLedgerEntryDto = Schemas["FinancialLedgerEntryDto"];
export type TransferFundsRequest = Schemas["TransferFundsRequest"];
export type TransferFundsResponse = Schemas["TransferFundsResponse"];

// Analytics & Calculations
export type OrganizationOverviewDto = Schemas["OrganizationOverviewDto"];
export type FeedStockProjectionItemDto = Schemas["FeedStockProjectionItemDto"];
export type BatchComparisonItemDto = Schemas["BatchComparisonItemDto"];
export type FarmComparisonDto = Schemas["FarmComparisonDto"];
export type EnclosureComparisonDto = Schemas["EnclosureComparisonDto"];
export type AnalyticsComparisonsDto = Schemas["AnalyticsComparisonsDto"];
export type CalculationRunDto = Schemas["CalculationRunDto"];
export type PersistBatchSnapshotResponse =
  Schemas["PersistBatchSnapshotResponse"];
export type BatchAnalyticsResponse = Schemas["BatchAnalyticsResponse"];
export type SimulateBreakEvenRequest = Schemas["SimulateBreakEvenRequest"];
export type RationPlanRequest = Schemas["RationPlanRequest"];
export type RationPlanResponse = Schemas["RationPlanResponse"];

// Notifications
export type NotificationDto = Schemas["NotificationDto"];
export type NotificationListResponse = Schemas["NotificationListResponse"];
export type MarkNotificationReadResponse =
  Schemas["MarkNotificationReadResponse"];
export type MarkAllNotificationsReadRequest =
  Schemas["MarkAllNotificationsReadRequest"];
export type MarkAllNotificationsReadResponse =
  Schemas["MarkAllNotificationsReadResponse"];
export type NotificationPreferenceDto = Schemas["NotificationPreferenceDto"];
export type UpsertNotificationPreferenceRequest =
  Schemas["UpsertNotificationPreferenceRequest"];

// Attachments
export type AttachmentDto = Schemas["AttachmentDto"];
export type CreateAttachmentRequest = Schemas["CreateAttachmentRequest"];
export type UploadAttachmentContentRequest =
  Schemas["UploadAttachmentContentRequest"];
export type DeleteAttachmentResponse = Schemas["DeleteAttachmentResponse"];

// Supply & Market Linkage
export type SupplierDto = Schemas["SupplierDto"];
export type CreateSupplierRequest = Schemas["CreateSupplierRequest"];
export type SupplierCatalogItemDto = Schemas["SupplierCatalogItemDto"];
export type CreateSupplierCatalogItemRequest =
  Schemas["CreateSupplierCatalogItemRequest"];
export type GroupBuyingPoolDto = Schemas["GroupBuyingPoolDto"];
export type CreateGroupBuyingPoolRequest =
  Schemas["CreateGroupBuyingPoolRequest"];
export type PurchaseOrderItemDto = Schemas["PurchaseOrderItemDto"];
export type PurchaseOrderDto = Schemas["PurchaseOrderDto"];
export type PurchaseOrderItemInput = Schemas["PurchaseOrderItemInput"];
export type CreatePurchaseOrderRequest = Schemas["CreatePurchaseOrderRequest"];
export type UpdatePurchaseOrderStatusRequest =
  Schemas["UpdatePurchaseOrderStatusRequest"];
export type ReceivePurchaseOrderRequest =
  Schemas["ReceivePurchaseOrderRequest"];
export type ReceivePurchaseOrderResponse =
  Schemas["ReceivePurchaseOrderResponse"];
export type BuyerDto = Schemas["BuyerDto"];
export type CreateBuyerRequest = Schemas["CreateBuyerRequest"];
export type HarvestListingDto = Schemas["HarvestListingDto"];
export type HarvestListingCreateResponse =
  Schemas["HarvestListingCreateResponse"];
export type CreateHarvestListingRequest =
  Schemas["CreateHarvestListingRequest"];
export type OfftakeOfferDto = Schemas["OfftakeOfferDto"];
export type CreateOfftakeOfferRequest = Schemas["CreateOfftakeOfferRequest"];
export type RespondOfftakeOfferRequest = Schemas["RespondOfftakeOfferRequest"];
export type FulfillOfftakeOfferRequest = Schemas["FulfillOfftakeOfferRequest"];
export type FulfillOfftakeOfferResponse =
  Schemas["FulfillOfftakeOfferResponse"];
export type BatchTraceabilityCardDto = Schemas["BatchTraceabilityCardDto"];

// Offline Sync
export type ConflictResolution = Schemas["ConflictResolution"];
export type DeviceDto = Schemas["DeviceDto"];
export type RegisterDeviceRequest = Schemas["RegisterDeviceRequest"];
export type RegisterDeviceResponse = Schemas["RegisterDeviceResponse"];
export type SyncCommand = Schemas["SyncCommand"];
export type SyncPushRequest = Schemas["SyncPushRequest"];
export type SyncPushItemResult = Schemas["SyncPushItemResult"];
export type SyncPushResponse = Schemas["SyncPushResponse"];
export type OutboxChangeEvent = Schemas["OutboxChangeEvent"];
export type SyncPullResponse = Schemas["SyncPullResponse"];
export type SyncConflictRecord = Schemas["SyncConflictRecord"];
export type ResolveSyncConflictRequest = Schemas["ResolveSyncConflictRequest"];

// Query parameter contracts accepted by backend handlers
export interface PaginationQuery {
  limit?: number;
}

export interface AuditLogQuery {
  entity_type?: string;
  entity_id?: string;
  limit?: number;
}

export interface SpeciesFilterQuery {
  category?: SpeciesCategory;
}

export interface FeedingGuidelineQuery {
  growth_stage_id?: string;
  production_profile_id?: string;
  active_only?: boolean;
  limit?: number;
}

export interface BiosecurityLogQuery {
  enclosure_id?: string;
  activity_type?: string;
  passed?: boolean;
  limit?: number;
}

export interface BatchSummaryQuery {
  status?: string;
  limit?: number;
}

export interface InventoryBalanceQuery {
  warehouse_id?: string;
  feed_product_id?: string;
  limit?: number;
}

export interface FcrQuery {
  mode?: FcrMode;
}

export interface ExpenseQuery {
  batch_id?: string;
  farm_id?: string;
  category_id?: string;
  limit?: number;
}

export interface SaleQuery {
  batch_id?: string;
  limit?: number;
}

export interface SyncPullQuery {
  cursor?: number;
  limit?: number;
}

export interface InventoryTxQuery {
  warehouse_id?: string;
  transaction_type?: string;
  status?: string;
  limit?: number;
}

export interface FeedingListQuery {
  batch_id?: string;
  enclosure_id?: string;
  limit?: number;
}

export interface SubscriptionQuery {
  organization_id?: string;
}

export interface FeedingVarianceQuery {
  date?: string;
}

export interface FeedProjectionQuery {
  lead_time_days?: number;
  safety_stock_days?: number;
}

export interface CalculationRunsQuery {
  batch_id?: string;
  unit_id?: string;
  calculation_type?: string;
  snapshot_date?: string;
  limit?: number;
}

export interface NotificationsQuery {
  channel?: string;
  severity?: string;
  unread_only?: boolean;
  limit?: number;
}

export interface AttachmentQuery {
  entity_type?: string;
  entity_id?: string;
  limit?: number;
}

export interface FinancialLedgerQuery {
  limit?: number;
}

export interface SuppliersQuery {
  category?: string;
  active_only?: boolean;
  limit?: number;
}

export interface PurchaseOrdersQuery {
  status?: string;
  supplier_id?: string;
  limit?: number;
}

export interface HarvestListingsQuery {
  status?: string;
  batch_id?: string;
  limit?: number;
}

export interface OfftakeOffersQuery {
  harvest_listing_id?: string;
  status?: string;
  limit?: number;
}

export interface ClientConfig {
  baseUrl: string;
  getToken?: () => Promise<string | null> | string | null;
  getOrganizationId?: () => Promise<string | null> | string | null;
}

/** Parses a backend JSON error body matching `ErrorEnvelope` (`code`, `message`, `details`). */
export function parseErrorEnvelope(rawBody: string): ErrorEnvelope | null {
  if (!rawBody.trim()) {
    return null;
  }
  try {
    const parsed: unknown = JSON.parse(rawBody);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      "code" in parsed &&
      "message" in parsed &&
      typeof parsed.code === "string" &&
      typeof parsed.message === "string"
    ) {
      return {
        code: parsed.code,
        message: parsed.message,
        details: "details" in parsed ? parsed.details : undefined,
      };
    }
  } catch {
    // Non-JSON responses fall back to rawBody inside ApiClientError.
  }
  return null;
}

/** Structured error thrown by `TernakMatricApiClient` when the API returns a non-2xx status. */
export class ApiClientError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details?: unknown;
  readonly rawBody: string;

  constructor(
    status: number,
    envelope: ErrorEnvelope | null,
    rawBody: string,
  ) {
    const detailText = envelope?.message ?? (rawBody || `HTTP ${status}`);
    super(`API ${status} (${envelope?.code ?? "HTTP_ERROR"}): ${detailText}`);
    this.name = "ApiClientError";
    this.status = status;
    this.code = envelope?.code ?? "HTTP_ERROR";
    this.details = envelope?.details;
    this.rawBody = rawBody;
  }
}

function buildQueryString(
  params?: Record<string, string | number | boolean | undefined | null>,
): string {
  if (!params) {
    return "";
  }
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== null) {
      search.set(key, String(value));
    }
  }
  const qs = search.toString();
  return qs ? `?${qs}` : "";
}

/** Typed REST API client consuming generated OpenAPI contracts for `apps/web` and `apps/mobile`. */
export class TernakMatricApiClient {
  private readonly baseUrl: string;

  constructor(private readonly config: ClientConfig) {
    this.baseUrl = config.baseUrl.replace(/\/+$/, "");
  }

  async request<T>(path: string, init: RequestInit = {}): Promise<T> {
    const headers = new Headers(init.headers);
    if (!headers.has("Accept")) {
      headers.set("Accept", "application/json");
    }
    if (init.body !== undefined && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }

    const token = await this.config.getToken?.();
    if (token) {
      headers.set("Authorization", `Bearer ${token}`);
    }
    const orgId = await this.config.getOrganizationId?.();
    if (orgId) {
      headers.set("X-Organization-Id", orgId);
    }

    const normalizedPath = path.startsWith("/") ? path : `/${path}`;
    const res = await fetch(`${this.baseUrl}${normalizedPath}`, {
      ...init,
      headers,
    });
    const text = await res.text();
    if (!res.ok) {
      throw new ApiClientError(res.status, parseErrorEnvelope(text), text);
    }
    if (!text.trim()) {
      return undefined as T;
    }
    return JSON.parse(text) as T;
  }

  async requestBlob(path: string, init: RequestInit = {}): Promise<Blob> {
    const headers = new Headers(init.headers);
    const token = await this.config.getToken?.();
    if (token) {
      headers.set("Authorization", `Bearer ${token}`);
    }
    const orgId = await this.config.getOrganizationId?.();
    if (orgId) {
      headers.set("X-Organization-Id", orgId);
    }

    const normalizedPath = path.startsWith("/") ? path : `/${path}`;
    const res = await fetch(`${this.baseUrl}${normalizedPath}`, {
      ...init,
      headers,
    });
    if (!res.ok) {
      const text = await res.text();
      throw new ApiClientError(res.status, parseErrorEnvelope(text), text);
    }
    return res.blob();
  }

  private get<Res>(
    path: string,
    query?: Record<string, string | number | boolean | undefined | null>,
  ): Promise<Res> {
    return this.request<Res>(`${path}${buildQueryString(query)}`, {
      method: "GET",
    });
  }

  private post<Req, Res>(path: string, body: Req): Promise<Res> {
    return this.request<Res>(path, {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  private patch<Req, Res>(path: string, body: Req): Promise<Res> {
    return this.request<Res>(path, {
      method: "PATCH",
      body: JSON.stringify(body),
    });
  }

  private put<Req, Res>(path: string, body: Req): Promise<Res> {
    return this.request<Res>(path, {
      method: "PUT",
      body: JSON.stringify(body),
    });
  }

  private delete<Res = void>(path: string): Promise<Res> {
    return this.request<Res>(path, {
      method: "DELETE",
    });
  }

  // System
  health(): Promise<HealthResponse> {
    return this.get<HealthResponse>("/health");
  }

  // Auth & Tenant
  register(body: RegisterRequest): Promise<AuthTokenResponse> {
    return this.post<RegisterRequest, AuthTokenResponse>(
      "/api/v1/auth/register",
      body,
    );
  }

  login(body: LoginRequest): Promise<AuthTokenResponse> {
    return this.post<LoginRequest, AuthTokenResponse>(
      "/api/v1/auth/login",
      body,
    );
  }

  logout(body?: LogoutRequest): Promise<LogoutResponse> {
    return this.post<LogoutRequest, LogoutResponse>(
      "/api/v1/auth/logout",
      body ?? {},
    );
  }

  refreshToken(body: RefreshTokenRequest): Promise<AuthTokenResponse> {
    return this.post<RefreshTokenRequest, AuthTokenResponse>(
      "/api/v1/auth/refresh",
      body,
    );
  }

  acceptInvite(body: AcceptInviteRequest): Promise<AuthTokenResponse> {
    return this.post<AcceptInviteRequest, AuthTokenResponse>(
      "/api/v1/auth/accept-invite",
      body,
    );
  }

  listOrganizations(): Promise<OrganizationDto[]> {
    return this.get<OrganizationDto[]>("/api/v1/organizations");
  }

  createOrganization(
    body: CreateOrganizationRequest,
  ): Promise<OrganizationDto> {
    return this.post<CreateOrganizationRequest, OrganizationDto>(
      "/api/v1/organizations",
      body,
    );
  }

  listMembers(organizationId: string): Promise<MemberDto[]> {
    return this.get<MemberDto[]>(
      `/api/v1/organizations/${encodeURIComponent(organizationId)}/members`,
    );
  }

  addMember(
    organizationId: string,
    body: InviteMemberRequest,
  ): Promise<MemberDto> {
    return this.post<InviteMemberRequest, MemberDto>(
      `/api/v1/organizations/${encodeURIComponent(organizationId)}/members`,
      body,
    );
  }

  listFarms(): Promise<FarmDto[]> {
    return this.get<FarmDto[]>("/api/v1/farms");
  }

  createFarm(body: CreateFarmRequest): Promise<FarmDto> {
    return this.post<CreateFarmRequest, FarmDto>("/api/v1/farms", body);
  }

  updateFarm(farmId: string, body: UpdateFarmRequest): Promise<FarmDto> {
    return this.patch<UpdateFarmRequest, FarmDto>(
      `/api/v1/farms/${encodeURIComponent(farmId)}`,
      body,
    );
  }

  listAuditLogs(query?: AuditLogQuery): Promise<AuditLogDto[]> {
    return this.get<AuditLogDto[]>("/api/v1/audit-logs", {
      entity_type: query?.entity_type,
      entity_id: query?.entity_id,
      limit: query?.limit,
    });
  }

  listPlans(): Promise<PlanDto[]> {
    return this.get<PlanDto[]>("/api/v1/plans");
  }

  getCurrentSubscription(): Promise<SubscriptionDto> {
    return this.get<SubscriptionDto>("/api/v1/subscriptions/current");
  }

  adminUpsertPlan(body: UpsertPlanRequest): Promise<PlanDto> {
    return this.post<UpsertPlanRequest, PlanDto>("/api/v1/admin/plans", body);
  }

  adminListSubscriptions(
    query?: SubscriptionQuery,
  ): Promise<SubscriptionDto[]> {
    return this.get<SubscriptionDto[]>("/api/v1/admin/subscriptions", {
      organization_id: query?.organization_id,
    });
  }

  adminAssignSubscription(
    organizationId: string,
    body: AssignSubscriptionRequest,
  ): Promise<SubscriptionDto> {
    return this.put<AssignSubscriptionRequest, SubscriptionDto>(
      `/api/v1/admin/organizations/${encodeURIComponent(organizationId)}/subscription`,
      body,
    );
  }

  // Enclosure
  listUnitTypes(): Promise<UnitTypeDto[]> {
    return this.get<UnitTypeDto[]>("/api/v1/unit-types");
  }

  adminUpsertUnitType(body: UpsertUnitTypeRequest): Promise<UnitTypeDto> {
    return this.post<UpsertUnitTypeRequest, UnitTypeDto>(
      "/api/v1/admin/unit-types",
      body,
    );
  }

  listProductionSystems(): Promise<ProductionSystemDto[]> {
    return this.get<ProductionSystemDto[]>("/api/v1/production-systems");
  }

  listEnclosures(): Promise<EnclosureDto[]> {
    return this.get<EnclosureDto[]>("/api/v1/enclosures");
  }

  createEnclosure(body: CreateEnclosureRequest): Promise<EnclosureDto> {
    return this.post<CreateEnclosureRequest, EnclosureDto>(
      "/api/v1/enclosures",
      body,
    );
  }

  getEnclosure(enclosureId: string): Promise<EnclosureDetailDto> {
    return this.get<EnclosureDetailDto>(
      `/api/v1/enclosures/${encodeURIComponent(enclosureId)}`,
    );
  }

  updateEnclosure(
    enclosureId: string,
    body: UpdateEnclosureRequest,
  ): Promise<EnclosureDto> {
    return this.patch<UpdateEnclosureRequest, EnclosureDto>(
      `/api/v1/enclosures/${encodeURIComponent(enclosureId)}`,
      body,
    );
  }

  calculateEnclosureCapacity(
    enclosureId: string,
    body: CalculateCapacityRequest,
  ): Promise<CalculationResultCapacityEvaluation> {
    return this.post<
      CalculateCapacityRequest,
      CalculationResultCapacityEvaluation
    >(
      `/api/v1/enclosures/${encodeURIComponent(enclosureId)}/calculate-capacity`,
      body,
    );
  }

  // Species
  listSpecies(query?: SpeciesFilterQuery): Promise<SpeciesDto[]> {
    return this.get<SpeciesDto[]>("/api/v1/species", {
      category: query?.category,
    });
  }

  createCustomSpecies(body: CreateSpeciesRequest): Promise<SpeciesDto> {
    return this.post<CreateSpeciesRequest, SpeciesDto>("/api/v1/species", body);
  }

  adminCreateSystemSpecies(body: CreateSpeciesRequest): Promise<SpeciesDto> {
    return this.post<CreateSpeciesRequest, SpeciesDto>(
      "/api/v1/admin/species",
      body,
    );
  }

  listSpeciesProfiles(speciesId: string): Promise<SpeciesProfileDto[]> {
    return this.get<SpeciesProfileDto[]>(
      `/api/v1/species/${encodeURIComponent(speciesId)}/profiles`,
    );
  }

  createSpeciesProfile(
    speciesId: string,
    body: CreateProfileRequest,
  ): Promise<SpeciesProfileDto> {
    return this.post<CreateProfileRequest, SpeciesProfileDto>(
      `/api/v1/species/${encodeURIComponent(speciesId)}/profiles`,
      body,
    );
  }

  listGrowthStages(profileId: string): Promise<GrowthStageDto[]> {
    return this.get<GrowthStageDto[]>(
      `/api/v1/species/profiles/${encodeURIComponent(profileId)}/growth-stages`,
    );
  }

  createGrowthStage(
    profileId: string,
    body: CreateGrowthStageRequest,
  ): Promise<GrowthStageDto> {
    return this.post<CreateGrowthStageRequest, GrowthStageDto>(
      `/api/v1/species/profiles/${encodeURIComponent(profileId)}/growth-stages`,
      body,
    );
  }

  listFeedingGuidelines(
    query?: FeedingGuidelineQuery,
  ): Promise<FeedingGuidelineDto[]> {
    return this.get<FeedingGuidelineDto[]>("/api/v1/feeding-guidelines", {
      growth_stage_id: query?.growth_stage_id,
      production_profile_id: query?.production_profile_id,
      active_only: query?.active_only,
      limit: query?.limit,
    });
  }

  createFeedingGuideline(
    body: CreateFeedingGuidelineRequest,
  ): Promise<FeedingGuidelineDto> {
    return this.post<CreateFeedingGuidelineRequest, FeedingGuidelineDto>(
      "/api/v1/feeding-guidelines",
      body,
    );
  }

  updateFeedingGuideline(
    guidelineId: string,
    body: UpdateFeedingGuidelineRequest,
  ): Promise<FeedingGuidelineDto> {
    return this.patch<UpdateFeedingGuidelineRequest, FeedingGuidelineDto>(
      `/api/v1/feeding-guidelines/${encodeURIComponent(guidelineId)}`,
      body,
    );
  }

  deleteFeedingGuideline(guidelineId: string): Promise<void> {
    return this.delete<void>(
      `/api/v1/feeding-guidelines/${encodeURIComponent(guidelineId)}`,
    );
  }

  // Production
  listBatches(): Promise<BatchDto[]> {
    return this.get<BatchDto[]>("/api/v1/batches");
  }

  listBatchSummaries(query?: BatchSummaryQuery): Promise<BatchDetailDto[]> {
    return this.get<BatchDetailDto[]>("/api/v1/batches/summary", {
      status: query?.status,
      limit: query?.limit,
    });
  }

  getBatch(batchId: string): Promise<BatchDetailDto> {
    return this.get<BatchDetailDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}`,
    );
  }

  createBatch(body: CreateBatchRequest): Promise<BatchDto> {
    return this.post<CreateBatchRequest, BatchDto>("/api/v1/batches", body);
  }

  updateBatch(batchId: string, body: UpdateBatchRequest): Promise<BatchDto> {
    return this.patch<UpdateBatchRequest, BatchDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}`,
      body,
    );
  }

  transferBatch(
    batchId: string,
    body: TransferBatchRequest,
  ): Promise<TransferBatchResponse> {
    return this.post<TransferBatchRequest, TransferBatchResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/transfer`,
      body,
    );
  }

  forecastBatchHarvest(
    batchId: string,
    body: HarvestForecastRequest,
  ): Promise<BatchHarvestForecastResponse> {
    return this.post<HarvestForecastRequest, BatchHarvestForecastResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/harvest-forecast`,
      body,
    );
  }

  listStockMovements(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<StockMovementDto[]> {
    return this.get<StockMovementDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/stock-movements`,
      { limit: query?.limit },
    );
  }

  recordStockMovement(
    batchId: string,
    body: StockMovementRequest,
  ): Promise<StockMovementResponse> {
    return this.post<StockMovementRequest, StockMovementResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/stock-movements`,
      body,
    );
  }

  reverseStockMovement(
    movementId: string,
    body: ReverseStockMovementRequest,
  ): Promise<StockMovementResponse> {
    return this.post<ReverseStockMovementRequest, StockMovementResponse>(
      `/api/v1/stock-movements/${encodeURIComponent(movementId)}/reverse`,
      body,
    );
  }

  listIndividualTags(batchId: string): Promise<IndividualTagDto[]> {
    return this.get<IndividualTagDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/tags`,
    );
  }

  registerIndividualTag(
    batchId: string,
    body: RegisterTagRequest,
  ): Promise<IndividualTagDto> {
    return this.post<RegisterTagRequest, IndividualTagDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/tags`,
      body,
    );
  }

  updateIndividualTag(
    batchId: string,
    tagId: string,
    body: UpdateIndividualTagRequest,
  ): Promise<IndividualTagDto> {
    return this.patch<UpdateIndividualTagRequest, IndividualTagDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/tags/${encodeURIComponent(tagId)}`,
      body,
    );
  }

  listGrowthSamples(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<GrowthSampleDto[]> {
    return this.get<GrowthSampleDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/growth-samples`,
      { limit: query?.limit },
    );
  }

  recordGrowthSample(
    batchId: string,
    body: CreateGrowthSampleRequest,
  ): Promise<GrowthSampleResponse> {
    return this.post<CreateGrowthSampleRequest, GrowthSampleResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/growth-samples`,
      body,
    );
  }

  listOutputs(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<ProductionOutputDto[]> {
    return this.get<ProductionOutputDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/outputs`,
      { limit: query?.limit },
    );
  }

  recordOutput(
    batchId: string,
    body: CreateOutputRequest,
  ): Promise<OutputResponse> {
    return this.post<CreateOutputRequest, OutputResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/outputs`,
      body,
    );
  }

  // Feeding & Inventory
  listWarehouses(): Promise<WarehouseDto[]> {
    return this.get<WarehouseDto[]>("/api/v1/warehouses");
  }

  createWarehouse(body: CreateWarehouseRequest): Promise<WarehouseDto> {
    return this.post<CreateWarehouseRequest, WarehouseDto>(
      "/api/v1/warehouses",
      body,
    );
  }

  listFeedProducts(): Promise<FeedProductDto[]> {
    return this.get<FeedProductDto[]>("/api/v1/feed-products");
  }

  createFeedProduct(body: CreateFeedProductRequest): Promise<FeedProductDto> {
    return this.post<CreateFeedProductRequest, FeedProductDto>(
      "/api/v1/feed-products",
      body,
    );
  }

  listFeedUnitConversions(
    feedProductId: string,
  ): Promise<FeedUnitConversionDto[]> {
    return this.get<FeedUnitConversionDto[]>(
      `/api/v1/feed-products/${encodeURIComponent(feedProductId)}/conversions`,
    );
  }

  createFeedUnitConversion(
    feedProductId: string,
    body: CreateFeedUnitConversionRequest,
  ): Promise<FeedUnitConversionDto> {
    return this.post<CreateFeedUnitConversionRequest, FeedUnitConversionDto>(
      `/api/v1/feed-products/${encodeURIComponent(feedProductId)}/conversions`,
      body,
    );
  }

  updateFeedUnitConversion(
    feedProductId: string,
    fromUnit: string,
    toUnit: string,
    body: UpdateFeedUnitConversionRequest,
  ): Promise<FeedUnitConversionDto> {
    return this.patch<UpdateFeedUnitConversionRequest, FeedUnitConversionDto>(
      `/api/v1/feed-products/${encodeURIComponent(feedProductId)}/conversions/${encodeURIComponent(fromUnit)}/${encodeURIComponent(toUnit)}`,
      body,
    );
  }

  deleteFeedUnitConversion(
    feedProductId: string,
    fromUnit: string,
    toUnit: string,
  ): Promise<void> {
    return this.delete<void>(
      `/api/v1/feed-products/${encodeURIComponent(feedProductId)}/conversions/${encodeURIComponent(fromUnit)}/${encodeURIComponent(toUnit)}`,
    );
  }

  listInventoryBalances(
    query?: InventoryBalanceQuery,
  ): Promise<InventoryBalanceDto[]> {
    return this.get<InventoryBalanceDto[]>("/api/v1/inventory/balances", {
      warehouse_id: query?.warehouse_id,
      feed_product_id: query?.feed_product_id,
      limit: query?.limit,
    });
  }

  listInventoryTransactions(
    query?: InventoryTxQuery,
  ): Promise<InventoryTransactionDto[]> {
    return this.get<InventoryTransactionDto[]>(
      "/api/v1/inventory/transactions",
      {
        warehouse_id: query?.warehouse_id,
        transaction_type: query?.transaction_type,
        status: query?.status,
        limit: query?.limit,
      },
    );
  }

  createInventoryTransaction(
    body: CreateInventoryTxRequest,
  ): Promise<InventoryTxResponse> {
    return this.post<CreateInventoryTxRequest, InventoryTxResponse>(
      "/api/v1/inventory/transactions",
      body,
    );
  }

  postInventoryTransaction(transactionId: string): Promise<InventoryTxResponse> {
    return this.post<Record<string, never>, InventoryTxResponse>(
      `/api/v1/inventory/transactions/${encodeURIComponent(transactionId)}/post`,
      {},
    );
  }

  voidInventoryTransaction(transactionId: string): Promise<InventoryTxResponse> {
    return this.post<Record<string, never>, InventoryTxResponse>(
      `/api/v1/inventory/transactions/${encodeURIComponent(transactionId)}/void`,
      {},
    );
  }

  reverseInventoryTransaction(
    transactionId: string,
    body: ReverseInventoryTxRequest,
  ): Promise<InventoryTxResponse> {
    return this.post<ReverseInventoryTxRequest, InventoryTxResponse>(
      `/api/v1/inventory/transactions/${encodeURIComponent(transactionId)}/reverse`,
      body,
    );
  }

  listFeedingRecords(query?: FeedingListQuery): Promise<FeedingRecordDto[]> {
    return this.get<FeedingRecordDto[]>("/api/v1/feeding", {
      batch_id: query?.batch_id,
      enclosure_id: query?.enclosure_id,
      limit: query?.limit,
    });
  }

  recordFeeding(body: RecordFeedingRequest): Promise<FeedingRecordResponse> {
    return this.post<RecordFeedingRequest, FeedingRecordResponse>(
      "/api/v1/feeding",
      body,
    );
  }

  getBatchFcr(
    batchId: string,
    query?: FcrQuery,
  ): Promise<CalculationResultFcrSummary> {
    return this.get<CalculationResultFcrSummary>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/fcr`,
      { mode: query?.mode },
    );
  }

  // Environment
  listEnvironmentMetrics(): Promise<EnvironmentMetricDto[]> {
    return this.get<EnvironmentMetricDto[]>("/api/v1/environment/metrics");
  }

  listEnclosureReadings(
    enclosureId: string,
  ): Promise<EnvironmentReadingDto[]> {
    return this.get<EnvironmentReadingDto[]>(
      `/api/v1/enclosures/${encodeURIComponent(enclosureId)}/environment`,
    );
  }

  listBatchReadings(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<EnvironmentReadingDto[]> {
    return this.get<EnvironmentReadingDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/environment`,
      { limit: query?.limit },
    );
  }

  recordManualReading(
    body: CreateReadingRequest,
  ): Promise<EnvironmentReadingDto> {
    return this.post<CreateReadingRequest, EnvironmentReadingDto>(
      "/api/v1/environment/readings",
      body,
    );
  }

  ingestIotReading(body: IotIngestRequest): Promise<EnvironmentReadingDto> {
    return this.post<IotIngestRequest, EnvironmentReadingDto>(
      "/api/v1/environment/iot-ingest",
      body,
    );
  }

  // Health & Biosecurity
  listVaccinations(batchId: string): Promise<VaccinationScheduleDto[]> {
    return this.get<VaccinationScheduleDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/vaccinations`,
    );
  }

  scheduleVaccination(
    batchId: string,
    body: CreateVaccinationScheduleRequest,
  ): Promise<VaccinationScheduleDto> {
    return this.post<CreateVaccinationScheduleRequest, VaccinationScheduleDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/vaccinations`,
      body,
    );
  }

  updateVaccinationStatus(
    vaccinationId: string,
    body: UpdateVaccinationStatusRequest,
  ): Promise<VaccinationScheduleDto> {
    return this.patch<UpdateVaccinationStatusRequest, VaccinationScheduleDto>(
      `/api/v1/vaccinations/${encodeURIComponent(vaccinationId)}`,
      body,
    );
  }

  listHealthRecords(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<HealthRecordDto[]> {
    return this.get<HealthRecordDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/health-records`,
      { limit: query?.limit },
    );
  }

  recordHealthEvent(
    batchId: string,
    body: CreateHealthRecordRequest,
  ): Promise<HealthRecordDto> {
    return this.post<CreateHealthRecordRequest, HealthRecordDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/health-records`,
      body,
    );
  }

  listMortalities(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<MortalityRecordDto[]> {
    return this.get<MortalityRecordDto[]>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/mortalities`,
      { limit: query?.limit },
    );
  }

  recordMortality(
    batchId: string,
    body: RecordMortalityRequest,
  ): Promise<MortalityResponse> {
    return this.post<RecordMortalityRequest, MortalityResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/mortalities`,
      body,
    );
  }

  listBiosecurityLogs(
    farmId: string,
    query?: BiosecurityLogQuery,
  ): Promise<BiosecurityLogDto[]> {
    return this.get<BiosecurityLogDto[]>(
      `/api/v1/farms/${encodeURIComponent(farmId)}/biosecurity-logs`,
      {
        enclosure_id: query?.enclosure_id,
        activity_type: query?.activity_type,
        passed: query?.passed,
        limit: query?.limit,
      },
    );
  }

  recordBiosecurityLog(
    farmId: string,
    body: CreateBiosecurityLogRequest,
  ): Promise<BiosecurityLogDto> {
    return this.post<CreateBiosecurityLogRequest, BiosecurityLogDto>(
      `/api/v1/farms/${encodeURIComponent(farmId)}/biosecurity-logs`,
      body,
    );
  }

  // Finance
  listExpenseCategories(): Promise<ExpenseCategoryDto[]> {
    return this.get<ExpenseCategoryDto[]>(
      "/api/v1/finance/expense-categories",
    );
  }

  createExpenseCategory(
    body: CreateExpenseCategoryRequest,
  ): Promise<ExpenseCategoryDto> {
    return this.post<CreateExpenseCategoryRequest, ExpenseCategoryDto>(
      "/api/v1/finance/expense-categories",
      body,
    );
  }

  listExpenses(query?: ExpenseQuery): Promise<ExpenseDto[]> {
    return this.get<ExpenseDto[]>("/api/v1/finance/expenses", {
      batch_id: query?.batch_id,
      farm_id: query?.farm_id,
      category_id: query?.category_id,
      limit: query?.limit,
    });
  }

  recordExpense(body: CreateExpenseRequest): Promise<ExpenseDto> {
    return this.post<CreateExpenseRequest, ExpenseDto>(
      "/api/v1/finance/expenses",
      body,
    );
  }

  listSales(query?: SaleQuery): Promise<SaleDto[]> {
    return this.get<SaleDto[]>("/api/v1/finance/sales", {
      batch_id: query?.batch_id,
      limit: query?.limit,
    });
  }

  recordSale(body: CreateSaleRequest): Promise<SaleResponse> {
    return this.post<CreateSaleRequest, SaleResponse>(
      "/api/v1/finance/sales",
      body,
    );
  }

  getBatchFinancialSummary(
    batchId: string,
  ): Promise<BatchFinancialSummaryResponse> {
    return this.get<BatchFinancialSummaryResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/financial-summary`,
    );
  }

  // Offline Sync
  listDevices(): Promise<DeviceDto[]> {
    return this.get<DeviceDto[]>("/api/v1/sync/devices");
  }

  registerDevice(body: RegisterDeviceRequest): Promise<RegisterDeviceResponse> {
    return this.post<RegisterDeviceRequest, RegisterDeviceResponse>(
      "/api/v1/sync/devices",
      body,
    );
  }

  revokeDevice(deviceId: string): Promise<DeviceDto> {
    return this.post<Record<string, never>, DeviceDto>(
      `/api/v1/sync/devices/${encodeURIComponent(deviceId)}/revoke`,
      {},
    );
  }

  pushSyncCommands(body: SyncPushRequest): Promise<SyncPushResponse> {
    return this.post<SyncPushRequest, SyncPushResponse>(
      "/api/v1/sync/push",
      body,
    );
  }

  pullSyncChanges(query?: SyncPullQuery): Promise<SyncPullResponse> {
    return this.get<SyncPullResponse>("/api/v1/sync/pull", {
      cursor: query?.cursor,
      limit: query?.limit,
    });
  }

  listSyncConflicts(): Promise<SyncConflictRecord[]> {
    return this.get<SyncConflictRecord[]>("/api/v1/sync/conflicts");
  }

  resolveSyncConflict(
    conflictId: string,
    body: ResolveSyncConflictRequest,
  ): Promise<SyncConflictRecord> {
    return this.post<ResolveSyncConflictRequest, SyncConflictRecord>(
      `/api/v1/sync/conflicts/${encodeURIComponent(conflictId)}/resolve`,
      body,
    );
  }

  // System Logs
  listSystemLogs(query?: ListLogsQuery): Promise<SystemLogArchiveDto[]> {
    return this.get<SystemLogArchiveDto[]>("/api/v1/system/logs", {
      service_name: query?.service_name,
      status: query?.status,
      limit: query?.limit,
    });
  }

  getSystemLogContent(
    fileName: string,
    query?: LogContentQuery,
  ): Promise<SystemLogContentDto> {
    return this.get<SystemLogContentDto>(
      `/api/v1/system/logs/${encodeURIComponent(fileName)}/content`,
      {
        limit: query?.limit,
        tail: query?.tail,
      },
    );
  }

  syncSystemLogs(): Promise<SyncLogsResponse> {
    return this.post<Record<string, never>, SyncLogsResponse>(
      "/api/v1/system/logs/sync",
      {},
    );
  }

  getLogStreamUrl(): string {
    return `${this.baseUrl}/api/v1/system/logs/stream`;
  }

  // IoT V2 Devices & Feeding Variance
  registerIotDevice(
    body: RegisterIotDeviceRequest,
  ): Promise<RegisterIotDeviceResponse> {
    return this.post<RegisterIotDeviceRequest, RegisterIotDeviceResponse>(
      "/api/v1/iot/devices",
      body,
    );
  }

  rotateIotDeviceKey(deviceId: string): Promise<RegisterIotDeviceResponse> {
    return this.post<Record<string, never>, RegisterIotDeviceResponse>(
      `/api/v1/iot/devices/${encodeURIComponent(deviceId)}/rotate-key`,
      {},
    );
  }

  ingestIotDeviceReading(
    deviceKey: string,
    body: IotIngestRequest,
  ): Promise<EnvironmentReadingDto> {
    return this.request<EnvironmentReadingDto>("/api/v1/iot/ingest", {
      method: "POST",
      headers: { "X-Device-Key": deviceKey },
      body: JSON.stringify(body),
    });
  }

  getBatchFeedingVariance(
    batchId: string,
    query?: FeedingVarianceQuery,
  ): Promise<FeedingVarianceDto> {
    return this.get<FeedingVarianceDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/feeding-variance`,
      { date: query?.date },
    );
  }

  // Analytics & Calculation Engine
  getAnalyticsOverview(): Promise<OrganizationOverviewDto> {
    return this.get<OrganizationOverviewDto>("/api/v1/analytics/overview");
  }

  listFeedStockProjections(
    query?: FeedProjectionQuery,
  ): Promise<FeedStockProjectionItemDto[]> {
    return this.get<FeedStockProjectionItemDto[]>(
      "/api/v1/analytics/feed-stock-projections",
      {
        lead_time_days: query?.lead_time_days,
        safety_stock_days: query?.safety_stock_days,
      },
    );
  }

  getAnalyticsComparisons(): Promise<AnalyticsComparisonsDto> {
    return this.get<AnalyticsComparisonsDto>("/api/v1/analytics/comparisons");
  }

  listCalculationRuns(
    query?: CalculationRunsQuery,
  ): Promise<CalculationRunDto[]> {
    return this.get<CalculationRunDto[]>("/api/v1/analytics/calculation-runs", {
      batch_id: query?.batch_id,
      unit_id: query?.unit_id,
      calculation_type: query?.calculation_type,
      snapshot_date: query?.snapshot_date,
      limit: query?.limit,
    });
  }

  persistBatchSnapshot(batchId: string): Promise<PersistBatchSnapshotResponse> {
    return this.post<Record<string, never>, PersistBatchSnapshotResponse>(
      `/api/v1/analytics/batches/${encodeURIComponent(batchId)}/snapshot`,
      {},
    );
  }

  getBatchAnalytics(batchId: string): Promise<BatchAnalyticsResponse> {
    return this.get<BatchAnalyticsResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/analytics`,
    );
  }

  simulateBatchBreakEven(
    batchId: string,
    body: SimulateBreakEvenRequest,
  ): Promise<CalculationResultBreakEvenSimulation> {
    return this.post<
      SimulateBreakEvenRequest,
      CalculationResultBreakEvenSimulation
    >(
      `/api/v1/batches/${encodeURIComponent(batchId)}/break-even-simulation`,
      body,
    );
  }

  computeBatchRationPlan(
    batchId: string,
    body?: RationPlanRequest,
  ): Promise<RationPlanResponse> {
    return this.post<RationPlanRequest, RationPlanResponse>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/ration-plan`,
      body ?? {},
    );
  }

  // Notifications & Channel Preferences
  listNotifications(
    query?: NotificationsQuery,
  ): Promise<NotificationListResponse> {
    return this.get<NotificationListResponse>("/api/v1/notifications", {
      channel: query?.channel,
      severity: query?.severity,
      unread_only: query?.unread_only,
      limit: query?.limit,
    });
  }

  markNotificationRead(
    notificationId: string,
  ): Promise<MarkNotificationReadResponse> {
    return this.patch<Record<string, never>, MarkNotificationReadResponse>(
      `/api/v1/notifications/${encodeURIComponent(notificationId)}/read`,
      {},
    );
  }

  markAllNotificationsRead(
    body?: MarkAllNotificationsReadRequest,
  ): Promise<MarkAllNotificationsReadResponse> {
    return this.post<
      MarkAllNotificationsReadRequest,
      MarkAllNotificationsReadResponse
    >("/api/v1/notifications/read-all", body ?? {});
  }

  listNotificationPreferences(): Promise<NotificationPreferenceDto[]> {
    return this.get<NotificationPreferenceDto[]>(
      "/api/v1/notifications/preferences",
    );
  }

  upsertNotificationPreference(
    body: UpsertNotificationPreferenceRequest,
  ): Promise<NotificationPreferenceDto> {
    return this.put<
      UpsertNotificationPreferenceRequest,
      NotificationPreferenceDto
    >("/api/v1/notifications/preferences", body);
  }

  // Attachments
  listAttachments(query?: AttachmentQuery): Promise<AttachmentDto[]> {
    return this.get<AttachmentDto[]>("/api/v1/attachments", {
      entity_type: query?.entity_type,
      entity_id: query?.entity_id,
      limit: query?.limit,
    });
  }

  createAttachment(body: CreateAttachmentRequest): Promise<AttachmentDto> {
    return this.post<CreateAttachmentRequest, AttachmentDto>(
      "/api/v1/attachments",
      body,
    );
  }

  uploadAttachmentContent(
    attachmentId: string,
    body: UploadAttachmentContentRequest,
  ): Promise<AttachmentDto> {
    return this.put<UploadAttachmentContentRequest, AttachmentDto>(
      `/api/v1/attachments/${encodeURIComponent(attachmentId)}/content`,
      body,
    );
  }

  getAttachmentContentUrl(attachmentId: string): string {
    return `${this.baseUrl}/api/v1/attachments/${encodeURIComponent(attachmentId)}/content`;
  }

  getAttachmentContentBlob(attachmentId: string): Promise<Blob> {
    return this.requestBlob(
      `/api/v1/attachments/${encodeURIComponent(attachmentId)}/content`,
    );
  }

  deleteAttachment(attachmentId: string): Promise<DeleteAttachmentResponse> {
    return this.delete<DeleteAttachmentResponse>(
      `/api/v1/attachments/${encodeURIComponent(attachmentId)}`,
    );
  }

  // Operational Financial Accounts & Ledger
  listFinancialAccounts(): Promise<FinancialAccountDto[]> {
    return this.get<FinancialAccountDto[]>("/api/v1/finance/accounts");
  }

  createFinancialAccount(
    body: CreateFinancialAccountRequest,
  ): Promise<FinancialAccountDto> {
    return this.post<CreateFinancialAccountRequest, FinancialAccountDto>(
      "/api/v1/finance/accounts",
      body,
    );
  }

  updateFinancialAccount(
    accountId: string,
    body: UpdateFinancialAccountRequest,
  ): Promise<FinancialAccountDto> {
    return this.patch<UpdateFinancialAccountRequest, FinancialAccountDto>(
      `/api/v1/finance/accounts/${encodeURIComponent(accountId)}`,
      body,
    );
  }

  listFinancialAccountLedger(
    accountId: string,
    query?: FinancialLedgerQuery,
  ): Promise<FinancialLedgerEntryDto[]> {
    return this.get<FinancialLedgerEntryDto[]>(
      `/api/v1/finance/accounts/${encodeURIComponent(accountId)}/ledger`,
      { limit: query?.limit },
    );
  }

  transferFinancialFunds(
    body: TransferFundsRequest,
  ): Promise<TransferFundsResponse> {
    return this.post<TransferFundsRequest, TransferFundsResponse>(
      "/api/v1/finance/accounts/transfer",
      body,
    );
  }

  // Supply & Market Linkage
  listSuppliers(query?: SuppliersQuery): Promise<SupplierDto[]> {
    return this.get<SupplierDto[]>("/api/v1/linkage/suppliers", {
      category: query?.category,
      active_only: query?.active_only,
      limit: query?.limit,
    });
  }

  createSupplier(body: CreateSupplierRequest): Promise<SupplierDto> {
    return this.post<CreateSupplierRequest, SupplierDto>(
      "/api/v1/linkage/suppliers",
      body,
    );
  }

  listSupplierCatalog(supplierId: string): Promise<SupplierCatalogItemDto[]> {
    return this.get<SupplierCatalogItemDto[]>(
      `/api/v1/linkage/suppliers/${encodeURIComponent(supplierId)}/catalog`,
    );
  }

  createSupplierCatalogItem(
    supplierId: string,
    body: CreateSupplierCatalogItemRequest,
  ): Promise<SupplierCatalogItemDto> {
    return this.post<CreateSupplierCatalogItemRequest, SupplierCatalogItemDto>(
      `/api/v1/linkage/suppliers/${encodeURIComponent(supplierId)}/catalog`,
      body,
    );
  }

  listGroupBuyingPools(): Promise<GroupBuyingPoolDto[]> {
    return this.get<GroupBuyingPoolDto[]>(
      "/api/v1/linkage/group-buying-pools",
    );
  }

  createGroupBuyingPool(
    body: CreateGroupBuyingPoolRequest,
  ): Promise<GroupBuyingPoolDto> {
    return this.post<CreateGroupBuyingPoolRequest, GroupBuyingPoolDto>(
      "/api/v1/linkage/group-buying-pools",
      body,
    );
  }

  listPurchaseOrders(
    query?: PurchaseOrdersQuery,
  ): Promise<PurchaseOrderDto[]> {
    return this.get<PurchaseOrderDto[]>("/api/v1/linkage/purchase-orders", {
      status: query?.status,
      supplier_id: query?.supplier_id,
      limit: query?.limit,
    });
  }

  createPurchaseOrder(
    body: CreatePurchaseOrderRequest,
  ): Promise<PurchaseOrderDto> {
    return this.post<CreatePurchaseOrderRequest, PurchaseOrderDto>(
      "/api/v1/linkage/purchase-orders",
      body,
    );
  }

  updatePurchaseOrderStatus(
    poId: string,
    body: UpdatePurchaseOrderStatusRequest,
  ): Promise<PurchaseOrderDto> {
    return this.patch<UpdatePurchaseOrderStatusRequest, PurchaseOrderDto>(
      `/api/v1/linkage/purchase-orders/${encodeURIComponent(poId)}/status`,
      body,
    );
  }

  receivePurchaseOrder(
    poId: string,
    body: ReceivePurchaseOrderRequest,
  ): Promise<ReceivePurchaseOrderResponse> {
    return this.post<ReceivePurchaseOrderRequest, ReceivePurchaseOrderResponse>(
      `/api/v1/linkage/purchase-orders/${encodeURIComponent(poId)}/receive`,
      body,
    );
  }

  listBuyers(): Promise<BuyerDto[]> {
    return this.get<BuyerDto[]>("/api/v1/linkage/buyers");
  }

  createBuyer(body: CreateBuyerRequest): Promise<BuyerDto> {
    return this.post<CreateBuyerRequest, BuyerDto>(
      "/api/v1/linkage/buyers",
      body,
    );
  }

  listHarvestListings(
    query?: HarvestListingsQuery,
  ): Promise<HarvestListingDto[]> {
    return this.get<HarvestListingDto[]>("/api/v1/linkage/harvest-listings", {
      status: query?.status,
      batch_id: query?.batch_id,
      limit: query?.limit,
    });
  }

  createHarvestListing(
    body: CreateHarvestListingRequest,
  ): Promise<HarvestListingCreateResponse> {
    return this.post<CreateHarvestListingRequest, HarvestListingCreateResponse>(
      "/api/v1/linkage/harvest-listings",
      body,
    );
  }

  getBatchTraceability(batchId: string): Promise<BatchTraceabilityCardDto> {
    return this.get<BatchTraceabilityCardDto>(
      `/api/v1/batches/${encodeURIComponent(batchId)}/traceability`,
    );
  }

  listOfftakeOffers(query?: OfftakeOffersQuery): Promise<OfftakeOfferDto[]> {
    return this.get<OfftakeOfferDto[]>("/api/v1/linkage/offtake-offers", {
      harvest_listing_id: query?.harvest_listing_id,
      status: query?.status,
      limit: query?.limit,
    });
  }

  createOfftakeOffer(
    body: CreateOfftakeOfferRequest,
  ): Promise<OfftakeOfferDto> {
    return this.post<CreateOfftakeOfferRequest, OfftakeOfferDto>(
      "/api/v1/linkage/offtake-offers",
      body,
    );
  }

  respondOfftakeOffer(
    offerId: string,
    body: RespondOfftakeOfferRequest,
  ): Promise<OfftakeOfferDto> {
    return this.patch<RespondOfftakeOfferRequest, OfftakeOfferDto>(
      `/api/v1/linkage/offtake-offers/${encodeURIComponent(offerId)}/respond`,
      body,
    );
  }

  fulfillOfftakeOffer(
    offerId: string,
    body: FulfillOfftakeOfferRequest,
  ): Promise<FulfillOfftakeOfferResponse> {
    return this.post<FulfillOfftakeOfferRequest, FulfillOfftakeOfferResponse>(
      `/api/v1/linkage/offtake-offers/${encodeURIComponent(offerId)}/fulfill`,
      body,
    );
  }
}
