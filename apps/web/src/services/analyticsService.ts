import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  AnalyticsComparisonsDto,
  BatchAnalyticsResponse,
  CalculationResultBreakEvenSimulation,
  CalculationRunDto,
  CalculationRunsQuery,
  FeedProjectionQuery,
  FeedStockProjectionItemDto,
  OrganizationOverviewDto,
  PersistBatchSnapshotResponse,
  RationPlanRequest,
  RationPlanResponse,
  SimulateBreakEvenRequest,
} from "@/types/operations";

export class AnalyticsService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  getOverview(): Promise<OrganizationOverviewDto> {
    return this.getClient().getAnalyticsOverview();
  }

  listFeedStockProjections(
    query?: FeedProjectionQuery,
  ): Promise<FeedStockProjectionItemDto[]> {
    return this.getClient().listFeedStockProjections(query);
  }

  getComparisons(): Promise<AnalyticsComparisonsDto> {
    return this.getClient().getAnalyticsComparisons();
  }

  listCalculationRuns(
    query?: CalculationRunsQuery,
  ): Promise<CalculationRunDto[]> {
    return this.getClient().listCalculationRuns(query);
  }

  persistBatchSnapshot(batchId: string): Promise<PersistBatchSnapshotResponse> {
    return this.getClient().persistBatchSnapshot(batchId);
  }

  getBatchAnalytics(batchId: string): Promise<BatchAnalyticsResponse> {
    return this.getClient().getBatchAnalytics(batchId);
  }

  simulateBatchBreakEven(
    batchId: string,
    payload: SimulateBreakEvenRequest,
  ): Promise<CalculationResultBreakEvenSimulation> {
    return this.getClient().simulateBatchBreakEven(batchId, payload);
  }

  computeBatchRationPlan(
    batchId: string,
    payload?: RationPlanRequest,
  ): Promise<RationPlanResponse> {
    return this.getClient().computeBatchRationPlan(batchId, payload);
  }
}

export const analyticsService = new AnalyticsService();
