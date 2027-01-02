import type { Page } from '@playwright/test';
import { expect, expandCluster, mountSampleProject, saveE2EScreenshot, test } from './fixtures';

interface Point {
  x: number;
  y: number;
}

async function getEdgeStartViewportPoint(page: Page, edgeId: string): Promise<Point> {
  return page.evaluate((id) => {
    const edgeEl = document.querySelector(`.react-flow__edge[data-id="${CSS.escape(id)}"]`);
    if (!edgeEl) {
      throw new Error(`Edge element not found for id: ${id}`);
    }
    const path = edgeEl.querySelector('path.react-flow__edge-path') as SVGPathElement | null;
    if (!path) {
      throw new Error(`Edge SVG path not found for id: ${id}`);
    }
    const svg = path.ownerSVGElement;
    if (!svg) {
      throw new Error(`Edge SVG owner not found for id: ${id}`);
    }
    const ctm = path.getScreenCTM();
    if (!ctm) {
      throw new Error(`Edge path screen CTM unavailable for id: ${id}`);
    }
    const localStart = path.getPointAtLength(0);
    const point = svg.createSVGPoint();
    point.x = localStart.x;
    point.y = localStart.y;
    const screenPoint = point.matrixTransform(ctm);
    return { x: screenPoint.x, y: screenPoint.y };
  }, edgeId);
}

test.describe('Per-symbol edge handles', () => {
  test('aligns outgoing SVG edge start with expanded symbol row handle and restores fallback on collapse', async ({
    page,
    sampleData,
  }, testInfo) => {
    await mountSampleProject(page, sampleData);
    await expandCluster(page, 'Orders');

    const serviceNodeId = 'class:App\\Domains\\Orders\\OrderCheckoutService';
    const serviceNode = page.locator(`.react-flow__node[data-id="${serviceNodeId.replace(/\\/g, '\\\\')}"]`);
    await expect(serviceNode).toBeVisible();

    const outgoingEdgeId =
      'class:App\\Domains\\Orders\\OrderCheckoutService->class:App\\Jobs\\DispatchOrderFulfillmentJob';
    await expect(
      page.locator(`.react-flow__edge[data-id="${outgoingEdgeId.replace(/\\/g, '\\\\')}"]`),
    ).toBeVisible();

    // Collapsed state has no per-symbol handles.
    await expect(serviceNode.locator('.arch-handle--symbol')).toHaveCount(0);

    // Expand inline symbols on OrderCheckoutService.
    await serviceNode.getByRole('button', { name: /Expand \d+ symbols? in OrderCheckoutService/ }).click();
    await expect(serviceNode.locator('.arch-entity-symbol-list')).toBeVisible();

    const placeOrderHandle = serviceNode.locator('.arch-handle--symbol[data-handleid="sym-src:placeOrder"]');
    await expect(placeOrderHandle).toBeVisible();

    const placeOrderRow = serviceNode.locator('.arch-entity-symbol-btn', { hasText: 'placeOrder' });
    await expect(placeOrderRow).toBeVisible();

    // Handle center Y should align with the matching symbol row button center Y.
    await expect
      .poll(async () => {
        const handleBox = await placeOrderHandle.boundingBox();
        const rowBox = await placeOrderRow.boundingBox();
        if (!handleBox || !rowBox) {
          return Number.POSITIVE_INFINITY;
        }
        const handleCenterY = handleBox.y + handleBox.height / 2;
        const rowCenterY = rowBox.y + rowBox.height / 2;
        return Math.abs(handleCenterY - rowCenterY);
      })
      .toBeLessThanOrEqual(4);

    // Outgoing SVG edge start coordinate should align with the per-symbol source handle.
    await expect
      .poll(async () => {
        const handleBox = await placeOrderHandle.boundingBox();
        if (!handleBox) {
          return Number.POSITIVE_INFINITY;
        }
        const handleCenterY = handleBox.y + handleBox.height / 2;
        const edgeStart = await getEdgeStartViewportPoint(page, outgoingEdgeId);
        return Math.abs(edgeStart.y - handleCenterY);
      })
      .toBeLessThanOrEqual(5);

    await saveE2EScreenshot(page, testInfo, 'symbol-handles');

    // Collapse symbols and confirm per-symbol handles disappear and edge re-attaches to fallback handle.
    await serviceNode.getByRole('button', { name: /Collapse \d+ symbols? in OrderCheckoutService/ }).click();
    await expect(serviceNode.locator('.arch-handle--symbol')).toHaveCount(0);

    const fallbackSourceHandle = serviceNode.locator('.react-flow__handle.source').first();
    await expect(fallbackSourceHandle).toBeVisible();

    await expect
      .poll(async () => {
        const fallbackBox = await fallbackSourceHandle.boundingBox();
        if (!fallbackBox) {
          return Number.POSITIVE_INFINITY;
        }
        const fallbackCenterY = fallbackBox.y + fallbackBox.height / 2;
        const edgeStart = await getEdgeStartViewportPoint(page, outgoingEdgeId);
        return Math.abs(edgeStart.y - fallbackCenterY);
      })
      .toBeLessThanOrEqual(5);
  });
});
