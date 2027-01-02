import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { test as base, expect, type Page, type TestInfo } from '@playwright/test';
import { createSampleMockData } from '../scripts/mock-sample-state.mjs';
import { buildTauriStubScript } from '../scripts/tauri-stub.mjs';

declare global {
  interface Window {
    __ARCHSEAM_MOCK_HAS_LISTENER__?: (eventName: string) => boolean;
    __ARCHSEAM_MOCK_EMIT__?: (eventName: string, payload: unknown) => number;
  }
}

export interface ArchSeamTestFixtures {
  /** Sample mock data shared with screenshot-web.mjs. */
  sampleData: ReturnType<typeof createSampleMockData>;
}

/**
 * Extended Playwright test fixture that fails the test if any `console.error`
 * or uncaught `pageerror` occurs during execution.
 */
export const test = base.extend<ArchSeamTestFixtures>({
  sampleData: async ({}, use) => {
    await use(createSampleMockData());
  },
  page: async ({ page }, use) => {
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];

    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        const loc = msg.location()?.url;
        consoleErrors.push(loc ? `${msg.text()} (${loc})` : msg.text());
      }
    });

    page.on('pageerror', (err) => {
      pageErrors.push(err instanceof Error ? err.stack || err.message : String(err));
    });

    await use(page);

    const errors = [
      ...consoleErrors.map((e) => `console.error: ${e}`),
      ...pageErrors.map((e) => `pageerror: ${e}`),
    ];
    expect(errors, `Unexpected browser errors:\n${errors.join('\n')}`).toEqual([]);
  },
});

export { expect };

/**
 * Injects the shared Tauri IPC stub before navigation, navigates to the app root,
 * and opens the sample project via the mocked menu event.
 */
export async function mountSampleProject(
  page: Page,
  sampleData: ReturnType<typeof createSampleMockData>,
): Promise<void> {
  await page.route('**/favicon.ico', (route) => route.fulfill({ status: 204, body: '' }));
  await page.addInitScript(buildTauriStubScript, { state: 'sample', sampleData });
  await page.goto('/', { waitUntil: 'networkidle' });
  await openSampleProjectOnCurrentPage(page, sampleData);
}

/**
 * Emits the recent-project menu event on an already-loaded page (including after `page.reload()`).
 */
export async function openSampleProjectOnCurrentPage(
  page: Page,
  sampleData: ReturnType<typeof createSampleMockData>,
): Promise<void> {
  await page.waitForFunction(
    () => window.__ARCHSEAM_MOCK_HAS_LISTENER__?.('archseam://menu-open-recent') === true,
    null,
    { timeout: 15_000 },
  );
  await page.evaluate((projectRoot) => {
    window.__ARCHSEAM_MOCK_EMIT__?.('archseam://menu-open-recent', projectRoot);
  }, sampleData.projectSummary.project_root);
  await expect(page.locator('.react-flow__node').first()).toBeVisible({ timeout: 15_000 });
}

/**
 * Expands a collapsed domain cluster by its accessible label and waits for entity nodes to appear.
 */
export async function expandCluster(page: Page, label: string): Promise<void> {
  await page.getByRole('button', { name: `Expand ${label} cluster` }).click();
  await expect(page.locator('.arch-entity').first()).toBeVisible({ timeout: 15_000 });
}

/**
 * Captures a PNG screenshot when `E2E_SCREENSHOTS_DIR` is set and the active project is Chromium.
 */
export async function saveE2EScreenshot(
  page: Page,
  testInfo: TestInfo,
  name: string,
): Promise<void> {
  const outDir = process.env.E2E_SCREENSHOTS_DIR;
  if (!outDir || testInfo.project.name !== 'chromium') {
    return;
  }
  await mkdir(outDir, { recursive: true });
  await page.screenshot({ path: path.join(outDir, `${name}.png`) });
}
