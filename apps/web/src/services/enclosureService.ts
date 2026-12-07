import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  CalculateCapacityRequest,
  CalculationResultCapacityEvaluation,
  CreateEnclosureRequest,
  CreateReadingRequest,
  EnclosureDto,
  EnvironmentMetricDto,
  EnvironmentReadingDto,
  IotIngestRequest,
  ProductionSystemDto,
  UnitTypeDto,
  UpdateEnclosureRequest,
} from "@/types/operations";

export class EnclosureService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listUnitTypes(): Promise<UnitTypeDto[]> {
    return this.getClient().listUnitTypes();
  }

  listProductionSystems(): Promise<ProductionSystemDto[]> {
    return this.getClient().listProductionSystems();
  }

  listEnclosures(): Promise<EnclosureDto[]> {
    return this.getClient().listEnclosures();
  }

  getEnclosure(enclosureId: string): Promise<EnclosureDto> {
    return this.getClient().getEnclosure(enclosureId);
  }

  createEnclosure(payload: CreateEnclosureRequest): Promise<EnclosureDto> {
    return this.getClient().createEnclosure(payload);
  }

  updateEnclosure(
    enclosureId: string,
    payload: UpdateEnclosureRequest,
  ): Promise<EnclosureDto> {
    return this.getClient().updateEnclosure(enclosureId, payload);
  }

  calculateCapacity(
    enclosureId: string,
    payload: CalculateCapacityRequest,
  ): Promise<CalculationResultCapacityEvaluation> {
    return this.getClient().calculateEnclosureCapacity(enclosureId, payload);
  }

  listEnvironmentMetrics(): Promise<EnvironmentMetricDto[]> {
    return this.getClient().listEnvironmentMetrics();
  }

  listEnclosureReadings(enclosureId: string): Promise<EnvironmentReadingDto[]> {
    return this.getClient().listEnclosureReadings(enclosureId);
  }

  recordManualReading(
    payload: CreateReadingRequest,
  ): Promise<EnvironmentReadingDto> {
    return this.getClient().recordManualReading(payload);
  }

  ingestIotReading(payload: IotIngestRequest): Promise<EnvironmentReadingDto> {
    return this.getClient().ingestIotReading(payload);
  }
}

export const enclosureService = new EnclosureService();
