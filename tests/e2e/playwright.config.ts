import fs from 'node:fs';
import { defineConfig } from '@playwright/test';

const MAC_CHROME_PATH = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const customChromePath = process.env.CHROME_EXECUTABLE_PATH;
const hasCustomChrome = Boolean(customChromePath && fs.existsSync(customChromePath));
const hasMacChrome = fs.existsSync(MAC_CHROME_PATH);

const browserTarget = hasCustomChrome && customChromePath
  ? { launchOptions: { executablePath: customChromePath } }
  : hasMacChrome
    ? { channel: 'chrome' as const }
    : {};

export default defineConfig({
  testDir: './tests',
  outputDir: 'test-results/artifacts',
  fullyParallel: false,
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 1 : 0,
  workers: process.env.PW_WORKERS ? Number(process.env.PW_WORKERS) : 2,
  timeout: 60_000,
  expect: {
    timeout: 10_000,
  },
  reporter: [
    ['list'],
    ['json', { outputFile: 'test-results/results.json' }],
  ],
  use: {
    baseURL: process.env.OPENHELM_BASE_URL || 'http://localhost:8080',
    headless: process.env.HEADLESS !== 'false',
    viewport: { width: 1440, height: 900 },
    actionTimeout: 15_000,
    navigationTimeout: 20_000,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    video: 'off',
  },
  projects: [
    {
      name: 'chromium',
      use: {
        ...browserTarget,
      },
    },
  ],
});
