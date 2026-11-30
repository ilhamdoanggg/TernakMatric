import {
  createMemoryHistory,
  createRouter,
  createWebHistory,
} from "vue-router";
import AnalyticsView from "@/views/AnalyticsView.vue";
import AuthView from "@/views/AuthView.vue";
import BatchDetailView from "@/views/BatchDetailView.vue";
import BatchesView from "@/views/BatchesView.vue";
import DashboardView from "@/views/DashboardView.vue";
import EnclosuresView from "@/views/EnclosuresView.vue";
import FarmsTeamView from "@/views/FarmsTeamView.vue";
import FinanceView from "@/views/FinanceView.vue";
import InventoryView from "@/views/InventoryView.vue";
import LogsDashboardView from "@/views/LogsDashboardView.vue";
import NotificationsView from "@/views/NotificationsView.vue";
import SpeciesView from "@/views/SpeciesView.vue";
import SupplyMarketView from "@/views/SupplyMarketView.vue";
import SyncConflictsView from "@/views/SyncConflictsView.vue";

export function createAppRouter() {
  const history = import.meta.env.SSR
    ? createMemoryHistory()
    : createWebHistory();

  return createRouter({
    history,
    routes: [
      {
        path: "/",
        name: "dashboard",
        component: DashboardView,
      },
      {
        path: "/login",
        name: "login",
        component: AuthView,
      },
      {
        path: "/register",
        name: "register",
        component: AuthView,
      },
      {
        path: "/batches",
        name: "batches",
        component: BatchesView,
      },
      {
        path: "/batches/:id",
        name: "batch-detail",
        component: BatchDetailView,
      },
      {
        path: "/enclosures",
        name: "enclosures",
        component: EnclosuresView,
      },
      {
        path: "/species",
        name: "species",
        component: SpeciesView,
      },
      {
        path: "/inventory",
        name: "inventory",
        component: InventoryView,
      },
      {
        path: "/finance",
        name: "finance",
        component: FinanceView,
      },
      {
        path: "/analytics",
        name: "analytics",
        component: AnalyticsView,
      },
      {
        path: "/supply-market",
        name: "supply-market",
        component: SupplyMarketView,
      },
      {
        path: "/notifications",
        name: "notifications",
        component: NotificationsView,
      },
      {
        path: "/farms",
        name: "farms",
        component: FarmsTeamView,
      },
      {
        path: "/sync",
        name: "sync",
        component: SyncConflictsView,
      },
      {
        path: "/logs",
        name: "logs",
        component: LogsDashboardView,
      },
    ],
  });
}
