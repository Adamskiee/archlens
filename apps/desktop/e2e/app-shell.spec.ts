import { expect, expandCluster, mountSampleProject, saveE2EScreenshot, test } from './fixtures';

test.describe('App shell smoke flows', () => {
  test('loads sample graph clusters and expands Orders cluster', async ({
    page,
    sampleData,
  }, testInfo) => {
    await mountSampleProject(page, sampleData);

    for (const cluster of sampleData.clusters) {
      await expect(page.locator('.react-flow__node', { hasText: cluster.label }).first()).toBeVisible();
    }
    await saveE2EScreenshot(page, testInfo, 'sample');

    await expandCluster(page, 'Orders');

    await expect(page.locator('.arch-entity', { hasText: 'OrderController' })).toBeVisible();
    await expect(page.locator('.arch-entity', { hasText: 'OrderCheckoutService' })).toBeVisible();
    await expect(page.locator('.arch-entity', { hasText: 'Order', hasNotText: 'OrderController' }).first()).toBeVisible();
    await saveE2EScreenshot(page, testInfo, 'expanded');
  });

  test('opens inspector and toggles source peek', async ({ page, sampleData }, testInfo) => {
    await mountSampleProject(page, sampleData);
    await expandCluster(page, 'Orders');

    await page.locator('.arch-entity', { hasText: 'OrderCheckoutService' }).click();
    const inspector = page.locator('aside.arch-inspector');
    await expect(inspector).toBeVisible();

    const peekToggle = inspector.locator('.arch-peek-toggle');
    await expect(peekToggle).toBeVisible();
    await peekToggle.click();

    const peekCode = inspector.locator('.arch-peek-code');
    await expect(peekCode).toBeVisible();
    await expect(peekCode).toContainText('placeOrder');
    await saveE2EScreenshot(page, testInfo, 'inspector');
  });

  test('toggles Git diff overlay on and off', async ({ page, sampleData }, testInfo) => {
    await mountSampleProject(page, sampleData);

    const diffButton = page.getByRole('button', { name: 'Toggle Git diff overlay' });
    await diffButton.click();

    await expect(page.locator('.arch-diff-summary, .arch-structural-bar').first()).toBeVisible({
      timeout: 15_000,
    });

    const structuralToggle = page.locator('.arch-structural-toggle');
    if ((await structuralToggle.count()) > 0) {
      if ((await structuralToggle.getAttribute('aria-expanded')) === 'false') {
        await structuralToggle.click();
      }
      await expect(page.locator('.arch-structural-body')).toBeVisible();
    }
    await saveE2EScreenshot(page, testInfo, 'diff');

    await diffButton.click();
    await expect(page.locator('.arch-diff-summary')).toBeHidden();
  });

  test('opens bottom panel and renders diagnostics list', async ({ page, sampleData }) => {
    await mountSampleProject(page, sampleData);

    await page.getByRole('button', { name: 'Toggle bottom panel' }).click();

    const bottomPanel = page.getByRole('region', { name: 'Bottom panel' });
    await expect(bottomPanel).toBeVisible();

    const diagnosticsTab = bottomPanel.getByRole('tab', { name: /^Diagnostics \(/ });
    await expect(diagnosticsTab).toHaveAttribute('aria-selected', 'true');
    await diagnosticsTab.click();

    const items = bottomPanel.locator('.arch-diagnostic-item');
    await expect(items).toHaveCount(sampleData.diagnostics.length);
    await expect(items.first()).toContainText(sampleData.diagnostics[0].message);
  });
});
