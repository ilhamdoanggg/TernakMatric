import type { LogState } from "./state";
import type {
  LogConnectionStatus,
  LogEntry,
  LogLevel,
  SystemLogArchiveDto,
  SystemLogContentDto,
} from "@/types/logs";

export const logMutations = {
  setArchives(state: LogState, archives: SystemLogArchiveDto[]) {
    state.archives = archives;
  },

  setLoadingArchives(state: LogState, loading: boolean) {
    state.loadingArchives = loading;
  },

  setSyncing(state: LogState, syncing: boolean) {
    state.syncing = syncing;
  },

  setSelectedArchive(state: LogState, archive: SystemLogArchiveDto | null) {
    state.selectedArchive = archive;
  },

  setLogContent(state: LogState, content: SystemLogContentDto | null) {
    state.logContent = content;
  },

  setLoadingContent(state: LogState, loading: boolean) {
    state.loadingContent = loading;
  },

  appendRealtimeLine(state: LogState, entry: LogEntry) {
    state.realtimeLines.push(entry);
    if (state.realtimeLines.length > 500) {
      state.realtimeLines.splice(0, state.realtimeLines.length - 500);
    }
  },

  clearRealtimeLines(state: LogState) {
    state.realtimeLines = [];
  },

  setConnectionStatus(state: LogState, status: LogConnectionStatus) {
    state.connectionStatus = status;
  },

  setAutoScroll(state: LogState, autoScroll: boolean) {
    state.autoScroll = autoScroll;
  },

  setSelectedLevel(state: LogState, level: LogLevel | "ALL") {
    state.selectedLevel = level;
  },

  setSearchFilter(state: LogState, query: string) {
    state.searchFilter = query;
  },

  setNotification(
    state: LogState,
    notification: { message: string; type: "success" | "error" } | null,
  ) {
    state.notification = notification;
  },
};
