import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  CalculationResultFcrSummary,
  CreateFeedProductRequest,
  CreateFeedUnitConversionRequest,
  CreateInventoryTxRequest,
  CreateWarehouseRequest,
  FcrQuery,
  FeedingRecordResponse,
  FeedProductDto,
  FeedUnitConversionDto,
  FeedingVarianceDto,
  FeedingVarianceQuery,
  InventoryBalanceDto,
  InventoryBalanceQuery,
  InventoryTxResponse,
  RecordFeedingRequest,
  UpdateFeedUnitConversionRequest,
  WarehouseDto,
} from "@/types/operations";

export class FeedingService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listWarehouses(): Promise<WarehouseDto[]> {
    return this.getClient().listWarehouses();
  }

  createWarehouse(payload: CreateWarehouseRequest): Promise<WarehouseDto> {
    return this.getClient().createWarehouse(payload);
  }

  listFeedProducts(): Promise<FeedProductDto[]> {
    return this.getClient().listFeedProducts();
  }

  createFeedProduct(payload: CreateFeedProductRequest): Promise<FeedProductDto> {
    return this.getClient().createFeedProduct(payload);
  }

  listConversions(feedProductId: string): Promise<FeedUnitConversionDto[]> {
    return this.getClient().listFeedUnitConversions(feedProductId);
  }

  createConversion(
    feedProductId: string,
    payload: CreateFeedUnitConversionRequest,
  ): Promise<FeedUnitConversionDto> {
    return this.getClient().createFeedUnitConversion(feedProductId, payload);
  }

  updateConversion(
    feedProductId: string,
    fromUnit: string,
    toUnit: string,
    payload: UpdateFeedUnitConversionRequest,
  ): Promise<FeedUnitConversionDto> {
    return this.getClient().updateFeedUnitConversion(
      feedProductId,
      fromUnit,
      toUnit,
      payload,
    );
  }

  deleteConversion(
    feedProductId: string,
    fromUnit: string,
    toUnit: string,
  ): Promise<void> {
    return this.getClient().deleteFeedUnitConversion(
      feedProductId,
      fromUnit,
      toUnit,
    );
  }

  listInventoryBalances(
    query?: InventoryBalanceQuery,
  ): Promise<InventoryBalanceDto[]> {
    return this.getClient().listInventoryBalances(query);
  }

  createInventoryTransaction(
    payload: CreateInventoryTxRequest,
  ): Promise<InventoryTxResponse> {
    return this.getClient().createInventoryTransaction(payload);
  }

  recordFeeding(payload: RecordFeedingRequest): Promise<FeedingRecordResponse> {
    return this.getClient().recordFeeding(payload);
  }

  getBatchFcr(
    batchId: string,
    query?: FcrQuery,
  ): Promise<CalculationResultFcrSummary> {
    return this.getClient().getBatchFcr(batchId, query);
  }

  getBatchFeedingVariance(
    batchId: string,
    query?: FeedingVarianceQuery,
  ): Promise<FeedingVarianceDto> {
    return this.getClient().getBatchFeedingVariance(batchId, query);
  }
}

export const feedingService = new FeedingService();
