import type { Locator, Page } from '@playwright/test';
import {
  expect,
  expandCluster,
  mountSampleProject,
  openSampleProjectOnCurrentPage,
  saveE2EScreenshot,
  test,
} from './fixtures';
import { PANEL_SIZE_BOUNDS, PANEL_SIZES_KEY } from '../src/utils/preferences';

async function dragSeparator(
  page: Page,
  separator: Locator,
  deltaX: number,
  deltaY: number,
): Promise<void> {
  const box = await separator.boundingBox();
  expect(box, 'Separator bounding box should be available').not.toBeNull();
  const startX = box!.x + box!.width / 2;
  const startY = box!.y + box!.height / 2;

  await page.mouse.move(startX, startY);
  await page.mouse.down();
  await page.mouse.move(startX + deltaX, startY + deltaY, { steps: 6 });
  await page.mouse.up();
}

async function readStoredPanelSizes(page: Page): Promise<Record<string, number> | null> {
  return page.evaluate((key) => {
    const raw = window.localStorage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  }, PANEL_SIZES_KEY);
}

test.describe('Resizable shell panels', () => {
  test('sidebar resizes via pointer drag, persists across reload, and resets on double-click', async ({
    page,
    sampleData,
  }) => {
    await mountSampleProject(page, sampleData);
    await page.getByRole('button', { name: 'Toggle sidebar' }).click();

    const sidebar = page.getByRole('complementary', { name: 'Sidebar' });
    const separator = page.getByRole('separator', { name: 'Resize sidebar' });
    await expect(sidebar).toBeVisible();
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.default),
    );

    const delta = 60;
    const expectedWidth = PANEL_SIZE_BOUNDS.sidebarWidth.default + delta;
    await dragSeparator(page, separator, delta, 0);

    await expect(separator).toHaveAttribute('aria-valuenow', String(expectedWidth));
    await expect.poll(async () => Math.round((await sidebar.boundingBox())?.width ?? 0)).toBeGreaterThanOrEqual(
      expectedWidth - 2,
    );
    await expect.poll(async () => (await readStoredPanelSizes(page))?.sidebarWidth).toBe(expectedWidth);

    await page.reload({ waitUntil: 'networkidle' });
    await openSampleProjectOnCurrentPage(page, sampleData);
    await page.getByRole('button', { name: 'Toggle sidebar' }).click();

    await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toHaveAttribute(
      'aria-valuenow',
      String(expectedWidth),
    );

    await page.getByRole('separator', { name: 'Resize sidebar' }).dblclick();
    await expect(page.getByRole('separator', { name: 'Resize sidebar' })).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.default),
    );
    await expect.poll(async () => (await readStoredPanelSizes(page))?.sidebarWidth).toBe(
      PANEL_SIZE_BOUNDS.sidebarWidth.default,
    );
  });

  test('inspector resizes via pointer drag, persists across reload, and resets on double-click', async ({
    page,
    sampleData,
  }, testInfo) => {
    await mountSampleProject(page, sampleData);
    await expandCluster(page, 'Orders');
    await page.locator('.arch-entity', { hasText: 'OrderCheckoutService' }).click();

    const inspector = page.locator('aside.arch-inspector');
    const separator = page.getByRole('separator', { name: 'Resize inspector' });
    await expect(inspector).toBeVisible();
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.inspectorWidth.default),
    );

    // Inspector splitter sits on the left edge (invertDelta), so dragging left increases width.
    const delta = 70;
    const expectedWidth = PANEL_SIZE_BOUNDS.inspectorWidth.default + delta;
    await dragSeparator(page, separator, -delta, 0);

    await expect(separator).toHaveAttribute('aria-valuenow', String(expectedWidth));
    await expect.poll(async () => (await readStoredPanelSizes(page))?.inspectorWidth).toBe(expectedWidth);
    await saveE2EScreenshot(page, testInfo, 'resized-panels');

    await page.reload({ waitUntil: 'networkidle' });
    await openSampleProjectOnCurrentPage(page, sampleData);
    await expandCluster(page, 'Orders');
    await page.locator('.arch-entity', { hasText: 'OrderCheckoutService' }).click();

    const reloadedSeparator = page.getByRole('separator', { name: 'Resize inspector' });
    await expect(reloadedSeparator).toHaveAttribute('aria-valuenow', String(expectedWidth));

    await reloadedSeparator.dblclick();
    await expect(reloadedSeparator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.inspectorWidth.default),
    );
  });

  test('bottom panel resizes via pointer drag, persists across reload, and resets on double-click', async ({
    page,
    sampleData,
  }) => {
    await mountSampleProject(page, sampleData);
    await page.getByRole('button', { name: 'Toggle bottom panel' }).click();

    const bottomPanel = page.getByRole('region', { name: 'Bottom panel' });
    const separator = page.getByRole('separator', { name: 'Resize bottom panel' });
    await expect(bottomPanel).toBeVisible();
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.bottomPanelHeight.default),
    );

    // Bottom panel splitter sits on the top edge (invertDelta), so dragging up increases height.
    const delta = 50;
    const expectedHeight = PANEL_SIZE_BOUNDS.bottomPanelHeight.default + delta;
    await dragSeparator(page, separator, 0, -delta);

    await expect(separator).toHaveAttribute('aria-valuenow', String(expectedHeight));
    await expect.poll(async () => (await readStoredPanelSizes(page))?.bottomPanelHeight).toBe(expectedHeight);

    await page.reload({ waitUntil: 'networkidle' });
    await openSampleProjectOnCurrentPage(page, sampleData);
    await page.getByRole('button', { name: 'Toggle bottom panel' }).click();

    const reloadedSeparator = page.getByRole('separator', { name: 'Resize bottom panel' });
    await expect(reloadedSeparator).toHaveAttribute('aria-valuenow', String(expectedHeight));

    await reloadedSeparator.dblclick();
    await expect(reloadedSeparator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.bottomPanelHeight.default),
    );
  });

  test('keyboard shortcuts resize and clamp sidebar separator cleanly', async ({
    page,
    sampleData,
  }) => {
    await mountSampleProject(page, sampleData);
    await page.getByRole('button', { name: 'Toggle sidebar' }).click();

    const separator = page.getByRole('separator', { name: 'Resize sidebar' });
    await separator.focus();

    const initial = PANEL_SIZE_BOUNDS.sidebarWidth.default;
    await expect(separator).toHaveAttribute('aria-valuenow', String(initial));

    await page.keyboard.press('ArrowRight');
    await expect(separator).toHaveAttribute('aria-valuenow', String(initial + 16));

    await page.keyboard.press('Shift+ArrowRight');
    await expect(separator).toHaveAttribute('aria-valuenow', String(initial + 48));

    await page.keyboard.press('ArrowLeft');
    await expect(separator).toHaveAttribute('aria-valuenow', String(initial + 32));

    await page.keyboard.press('Home');
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.min),
    );

    await page.keyboard.press('ArrowLeft');
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.min),
    );

    await page.keyboard.press('End');
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.max),
    );

    await page.keyboard.press('ArrowRight');
    await expect(separator).toHaveAttribute(
      'aria-valuenow',
      String(PANEL_SIZE_BOUNDS.sidebarWidth.max),
    );
  });
});
