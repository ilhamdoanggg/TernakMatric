import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  BatchDetailDto,
  BatchDto,
  BatchHarvestForecastResponse,
  BatchSummaryQuery,
  CreateBatchRequest,
  CreateGrowthSampleRequest,
  CreateHealthRecordRequest,
  CreateOutputRequest,
  CreateVaccinationScheduleRequest,
  GrowthSampleDto,
  GrowthSampleResponse,
  HarvestForecastRequest,
  HealthRecordDto,
  IndividualTagDto,
  MortalityRecordDto,
  MortalityResponse,
  OutputResponse,
  PaginationQuery,
  ProductionOutputDto,
  RecordMortalityRequest,
  RegisterTagRequest,
  StockMovementRequest,
  StockMovementResponse,
  TransferBatchRequest,
  TransferBatchResponse,
  UpdateBatchRequest,
  UpdateIndividualTagRequest,
  UpdateVaccinationStatusRequest,
  VaccinationScheduleDto,
} from "@/types/operations";

export class ProductionService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listBatches(): Promise<BatchDto[]> {
    return this.getClient().listBatches();
  }

  listBatchSummaries(query?: BatchSummaryQuery): Promise<BatchDetailDto[]> {
    return this.getClient().listBatchSummaries(query);
  }

  getBatch(batchId: string): Promise<BatchDetailDto> {
    return this.getClient().getBatch(batchId);
  }

  createBatch(payload: CreateBatchRequest): Promise<BatchDto> {
    return this.getClient().createBatch(payload);
  }

  updateBatch(batchId: string, payload: UpdateBatchRequest): Promise<BatchDto> {
    return this.getClient().updateBatch(batchId, payload);
  }

  transferBatch(
    batchId: string,
    payload: TransferBatchRequest,
  ): Promise<TransferBatchResponse> {
    return this.getClient().transferBatch(batchId, payload);
  }

  forecastHarvest(
    batchId: string,
    payload: HarvestForecastRequest,
  ): Promise<BatchHarvestForecastResponse> {
    return this.getClient().forecastBatchHarvest(batchId, payload);
  }

  recordStockMovement(
    batchId: string,
    payload: StockMovementRequest,
  ): Promise<StockMovementResponse> {
    return this.getClient().recordStockMovement(batchId, payload);
  }

  listTags(batchId: string): Promise<IndividualTagDto[]> {
    return this.getClient().listIndividualTags(batchId);
  }

  registerTag(
    batchId: string,
    payload: RegisterTagRequest,
  ): Promise<IndividualTagDto> {
    return this.getClient().registerIndividualTag(batchId, payload);
  }

  updateTag(
    batchId: string,
    tagId: string,
    payload: UpdateIndividualTagRequest,
  ): Promise<IndividualTagDto> {
    return this.getClient().updateIndividualTag(batchId, tagId, payload);
  }

  listGrowthSamples(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<GrowthSampleDto[]> {
    return this.getClient().listGrowthSamples(batchId, query);
  }

  recordGrowthSample(
    batchId: string,
    payload: CreateGrowthSampleRequest,
  ): Promise<GrowthSampleResponse> {
    return this.getClient().recordGrowthSample(batchId, payload);
  }

  listOutputs(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<ProductionOutputDto[]> {
    return this.getClient().listOutputs(batchId, query);
  }

  recordOutput(
    batchId: string,
    payload: CreateOutputRequest,
  ): Promise<OutputResponse> {
    return this.getClient().recordOutput(batchId, payload);
  }

  listVaccinations(batchId: string): Promise<VaccinationScheduleDto[]> {
    return this.getClient().listVaccinations(batchId);
  }

  scheduleVaccination(
    batchId: string,
    payload: CreateVaccinationScheduleRequest,
  ): Promise<VaccinationScheduleDto> {
    return this.getClient().scheduleVaccination(batchId, payload);
  }

  updateVaccinationStatus(
    vaccinationId: string,
    payload: UpdateVaccinationStatusRequest,
  ): Promise<VaccinationScheduleDto> {
    return this.getClient().updateVaccinationStatus(vaccinationId, payload);
  }

  listHealthRecords(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<HealthRecordDto[]> {
    return this.getClient().listHealthRecords(batchId, query);
  }

  recordHealthEvent(
    batchId: string,
    payload: CreateHealthRecordRequest,
  ): Promise<HealthRecordDto> {
    return this.getClient().recordHealthEvent(batchId, payload);
  }

  listMortalities(
    batchId: string,
    query?: PaginationQuery,
  ): Promise<MortalityRecordDto[]> {
    return this.getClient().listMortalities(batchId, query);
  }

  recordMortality(
    batchId: string,
    payload: RecordMortalityRequest,
  ): Promise<MortalityResponse> {
    return this.getClient().recordMortality(batchId, payload);
  }
}

export const productionService = new ProductionService();
