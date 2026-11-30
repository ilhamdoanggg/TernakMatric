import { reactive } from "vue";
import type {
  LogConnectionStatus,
  LogEntry,
  LogLevel,
  SystemLogArchiveDto,
  SystemLogContentDto,
} from "@/types/logs";

export interface LogState {
  archives: SystemLogArchiveDto[];
  loadingArchives: boolean;
  syncing: boolean;
  selectedArchive: SystemLogArchiveDto | null;
  logContent: SystemLogContentDto | null;
  loadingContent: boolean;
  realtimeLines: LogEntry[];
  connectionStatus: LogConnectionStatus;
  autoScroll: boolean;
  selectedLevel: LogLevel | "ALL";
  searchFilter: string;
  notification: { message: string; type: "success" | "error" } | null;
}

export function createInitialLogState(): LogState {
  return {
    archives: [],
    loadingArchives: false,
    syncing: false,
    selectedArchive: null,
    logContent: null,
    loadingContent: false,
    realtimeLines: [],
    connectionStatus: "disconnected",
    autoScroll: true,
    selectedLevel: "ALL",
    searchFilter: "",
    notification: null,
  };
}

export const logState = reactive<LogState>(createInitialLogState());
