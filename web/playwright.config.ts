import { defineConfig, devices } from '@playwright/test'
import { env } from 'node:process'

const baseURL = new URL(env.PASSENGER_E2E_URL ?? 'http://127.0.0.1:8082')
if (baseURL.protocol !== 'http:' || !['127.0.0.1', 'localhost'].includes(baseURL.hostname)) {
  throw new Error('Passenger E2E requires a local disposable Compose stack')
}

export default defineConfig({
  testDir: './e2e',
  testMatch: '**/*.pw.ts',
  timeout: 120_000,
  expect: { timeout: 15_000 },
  workers: 1,
  reporter: 'list',
  preserveOutput: 'never',
  use: {
    ...devices['Desktop Chrome'],
    baseURL: baseURL.href,
    actionTimeout: 20_000,
    channel: env.PASSENGER_E2E_CHANNEL,
    trace: 'off',
    screenshot: 'off',
    video: 'off',
  },
})
