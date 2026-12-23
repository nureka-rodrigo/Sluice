import { defineConfig, type Plugin } from "vite";
import solid from "vite-plugin-solid";

// Tauri expects a fixed port and must not have the screen cleared.
const host = process.env.TAURI_DEV_HOST;

/** Loads the made-up PC ahead of the app, so the page works in a plain browser. Never in a build. */
const demo: Plugin = {
  name: "sluice-demo",
  apply: "serve",
  transformIndexHtml: () => [{ tag: "script", attrs: { type: "module", src: "/src/demo/start.ts" }, injectTo: "head-prepend" }],
};

export default defineConfig({
  plugins: [solid(), demo],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "es2022",
  },
});
