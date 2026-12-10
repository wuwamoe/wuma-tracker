import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
// Tauri doesn't have a Node.js server to do proper SSR
// so we use adapter-static to prerender the app (SSG)
// See: https://v2.tauri.app/start/frontend/sveltekit/ for more info
import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import Icons from 'unplugin-icons/vite';

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;
// @ts-expect-error process is a nodejs global
const mockIpc = process.env.WUMA_MOCK_IPC === "1";

/** Dev only: loads scripts/dev/mock-ipc.js before the app (bun run dev:mock). */
const mockIpcPlugin = {
  name: "wuma-mock-ipc",
  apply: "serve",
  enforce: "pre",
  /** @param {string} code @param {string} id */
  transform(code, id) {
    if (!id.replaceAll("\\", "/").endsWith("/src/routes/+layout.svelte")) return;
    return code.replace(
      /<script[^>]*>/,
      (/** @type {string} */ tag) => `${tag}\n  import '/scripts/dev/mock-ipc.js';`,
    );
  },
};

// https://vitejs.dev/config/
export default defineConfig(async () => ({
  plugins: [
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter(),
      alias: {
        "@/*": "./src/lib/*",
        // SvelteKit 3 no longer provides $lib on its own.
        $lib: "src/lib",
      },
    }),
    Icons({
      compiler: 'svelte',
    }),
    ...(mockIpc ? [mockIpcPlugin] : []),
  ],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
