import { defineConfig } from "@playwright/test";

// The UI against `vite preview` with mocked IPC (tests/e2e/mock.ts). The real app (WebKitGTK +
// Rust backend) is tested end to end with tauri-driver in e2e/.
export default defineConfig({
  testDir: "tests/e2e",
  fullyParallel: true,
  retries: 0,
  use: { baseURL: "http://127.0.0.1:4173", trace: "retain-on-failure" },
  webServer: {
    command: "npm run build && npx vite preview --port 4173 --strictPort --host 127.0.0.1",
    url: "http://127.0.0.1:4173",
    reuseExistingServer: false,
    timeout: 180_000,
  },
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
});
