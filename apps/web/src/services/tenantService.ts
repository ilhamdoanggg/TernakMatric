import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  AuditLogDto,
  AuditLogQuery,
  BiosecurityLogDto,
  BiosecurityLogQuery,
  CreateBiosecurityLogRequest,
  CreateFarmRequest,
  FarmDto,
  UpdateFarmRequest,
} from "@/types/operations";

export class TenantService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listFarms(): Promise<FarmDto[]> {
    return this.getClient().listFarms();
  }

  createFarm(payload: CreateFarmRequest): Promise<FarmDto> {
    return this.getClient().createFarm(payload);
  }

  updateFarm(farmId: string, payload: UpdateFarmRequest): Promise<FarmDto> {
    return this.getClient().updateFarm(farmId, payload);
  }

  listAuditLogs(query?: AuditLogQuery): Promise<AuditLogDto[]> {
    return this.getClient().listAuditLogs(query);
  }

  listBiosecurityLogs(
    farmId: string,
    query?: BiosecurityLogQuery,
  ): Promise<BiosecurityLogDto[]> {
    return this.getClient().listBiosecurityLogs(farmId, query);
  }

  recordBiosecurityLog(
    farmId: string,
    payload: CreateBiosecurityLogRequest,
  ): Promise<BiosecurityLogDto> {
    return this.getClient().recordBiosecurityLog(farmId, payload);
  }
}

export const tenantService = new TenantService();
