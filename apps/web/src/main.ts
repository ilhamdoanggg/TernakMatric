import { createSSRApp } from "vue";
import App from "./App.vue";
import { createAppRouter } from "./router";
import { createWebStores, WEB_STORES_KEY } from "./stores";
import "./style.css";

export function createApp() {
  const app = createSSRApp(App);
  const router = createAppRouter();
  const stores = createWebStores();
  app.provide(WEB_STORES_KEY, stores);
  app.use(router);
  return { app, router, stores };
}
