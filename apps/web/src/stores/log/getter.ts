import { computed } from "vue";
import type { LogState } from "./state";

export function createLogGetters(state: LogState) {
  const filteredLines = computed(() => {
    return state.realtimeLines.filter((entry) => {
      if (state.selectedLevel !== "ALL" && entry.level !== state.selectedLevel) {
        return false;
      }
      if (state.searchFilter.trim()) {
        const q = state.searchFilter.toLowerCase();
        return entry.raw.toLowerCase().includes(q);
      }
      return true;
    });
  });

  const totalArchives = computed(() => state.archives.length);

  const activeArchives = computed(
    () => state.archives.filter((a) => a.status === "active").length,
  );

  const isStreamingLive = computed(() => state.connectionStatus === "live");

  return {
    filteredLines,
    totalArchives,
    activeArchives,
    isStreamingLive,
  };
}
