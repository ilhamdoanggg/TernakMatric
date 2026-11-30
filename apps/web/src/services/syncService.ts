import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  DeviceDto,
  EnvironmentReadingDto,
  IotIngestRequest,
  RegisterDeviceRequest,
  RegisterDeviceResponse,
  RegisterIotDeviceRequest,
  RegisterIotDeviceResponse,
  ResolveSyncConflictRequest,
  SyncConflictRecord,
  SyncPullQuery,
  SyncPullResponse,
  SyncPushRequest,
  SyncPushResponse,
} from "@/types/operations";

export class SyncService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listDevices(): Promise<DeviceDto[]> {
    return this.getClient().listDevices();
  }

  registerDevice(
    payload: RegisterDeviceRequest,
  ): Promise<RegisterDeviceResponse> {
    return this.getClient().registerDevice(payload);
  }

  revokeDevice(deviceId: string): Promise<DeviceDto> {
    return this.getClient().revokeDevice(deviceId);
  }

  registerIotDevice(
    payload: RegisterIotDeviceRequest,
  ): Promise<RegisterIotDeviceResponse> {
    return this.getClient().registerIotDevice(payload);
  }

  rotateIotDeviceKey(deviceId: string): Promise<RegisterIotDeviceResponse> {
    return this.getClient().rotateIotDeviceKey(deviceId);
  }

  ingestIotReading(
    deviceKey: string,
    payload: IotIngestRequest,
  ): Promise<EnvironmentReadingDto> {
    return this.getClient().ingestIotDeviceReading(deviceKey, payload);
  }

  pushCommands(payload: SyncPushRequest): Promise<SyncPushResponse> {
    return this.getClient().pushSyncCommands(payload);
  }

  pullChanges(query?: SyncPullQuery): Promise<SyncPullResponse> {
    return this.getClient().pullSyncChanges(query);
  }

  listConflicts(): Promise<SyncConflictRecord[]> {
    return this.getClient().listSyncConflicts();
  }

  resolveConflict(
    conflictId: string,
    payload: ResolveSyncConflictRequest,
  ): Promise<SyncConflictRecord> {
    return this.getClient().resolveSyncConflict(conflictId, payload);
  }
}

export const syncService = new SyncService();
