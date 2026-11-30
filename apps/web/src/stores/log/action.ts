import type { LogService } from "@/services/logService";
import { logMutations } from "./mutation";
import type { LogState } from "./state";
import type { SystemLogArchiveDto } from "@/types/logs";

export function createLogActions(state: LogState, logService: LogService) {
  let streamAbortController: AbortController | null = null;
  let notificationTimeout: ReturnType<typeof setTimeout> | null = null;

  function showNotification(
    message: string,
    type: "success" | "error" = "success",
  ) {
    if (import.meta.env.SSR) {
      logMutations.setNotification(state, { message, type });
      return;
    }
    if (notificationTimeout) {
      clearTimeout(notificationTimeout);
    }
    logMutations.setNotification(state, { message, type });
    notificationTimeout = setTimeout(() => {
      logMutations.setNotification(state, null);
    }, 4000);
  }

  async function checkHealth() {
    try {
      state.apiHealth = await logService.health();
    } catch {
      state.apiHealth = null;
    }
  }

  async function fetchArchives() {
    logMutations.setLoadingArchives(state, true);
    try {
      const data = await logService.listArchives({ limit: 100 });
      logMutations.setArchives(state, data);
    } catch (err) {
      showNotification(
        `Gagal memuat arsip log: ${(err as Error)?.message ?? "Terjadi kesalahan"}`,
        "error",
      );
    } finally {
      logMutations.setLoadingArchives(state, false);
    }
  }

  async function syncLogs() {
    logMutations.setSyncing(state, true);
    try {
      const res = await logService.sync();
      showNotification(
        `Berhasil menyinkronkan ${res.synced_archives} berkas log ke database dari ${res.log_dir}.`,
        "success",
      );
      await fetchArchives();
    } catch (err) {
      showNotification(
        `Gagal sinkronisasi log: ${(err as Error)?.message ?? "Terjadi kesalahan"}`,
        "error",
      );
    } finally {
      logMutations.setSyncing(state, false);
    }
  }

  async function fetchContent(
    fileName: string,
    limit: number = 500,
    tail: boolean = true,
  ) {
    logMutations.setLoadingContent(state, true);
    try {
      const res = await logService.getContent(fileName, limit, tail);
      logMutations.setLogContent(state, res);
    } catch (err) {
      showNotification(
        `Gagal membaca berkas log '${fileName}': ${(err as Error)?.message ?? "Terjadi kesalahan"}`,
        "error",
      );
    } finally {
      logMutations.setLoadingContent(state, false);
    }
  }

  function selectArchive(archive: SystemLogArchiveDto) {
    logMutations.setSelectedArchive(state, archive);
    void fetchContent(archive.file_name, 500, true);
  }

  function clearSelectedArchive() {
    logMutations.setSelectedArchive(state, null);
    logMutations.setLogContent(state, null);
  }

  function startRealtimeStream() {
    if (import.meta.env.SSR) return;
    stopRealtimeStream();

    streamAbortController = new AbortController();
    void logService.streamRealtimeLogs(
      (entry) => {
        if (state.connectionStatus === "live") {
          logMutations.appendRealtimeLine(state, entry);
        }
      },
      (status) => {
        logMutations.setConnectionStatus(state, status);
      },
      streamAbortController.signal,
    );
  }

  function stopRealtimeStream() {
    if (streamAbortController) {
      streamAbortController.abort();
      streamAbortController = null;
    }
    logMutations.setConnectionStatus(state, "disconnected");
  }

  function togglePause() {
    if (state.connectionStatus === "live") {
      logMutations.setConnectionStatus(state, "paused");
    } else if (state.connectionStatus === "paused") {
      logMutations.setConnectionStatus(state, "live");
    } else {
      startRealtimeStream();
    }
  }

  function clearRealtimeLines() {
    logMutations.clearRealtimeLines(state);
  }

  function setAutoScroll(value: boolean) {
    logMutations.setAutoScroll(state, value);
  }

  function setSelectedLevel(level: LogState["selectedLevel"]) {
    logMutations.setSelectedLevel(state, level);
  }

  function setSearchFilter(query: string) {
    logMutations.setSearchFilter(state, query);
  }

  return {
    checkHealth,
    fetchArchives,
    syncLogs,
    fetchContent,
    selectArchive,
    clearSelectedArchive,
    startRealtimeStream,
    stopRealtimeStream,
    togglePause,
    clearRealtimeLines,
    setAutoScroll,
    setSelectedLevel,
    setSearchFilter,
    showNotification,
  };
}
