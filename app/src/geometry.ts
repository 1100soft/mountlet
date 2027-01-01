// The size of every part of the page at each zoom step, in whole pixels. The styles get them
// as variables, and the native side computes the windows from the same numbers.

import { MAX_ZOOM_STEP, MIN_ZOOM_STEP, zoomFactor } from "./model.ts";

/** Python/Qt uses round-to-even. Keep every discrete pixel metric identical. */
function roundToEven(value: number): number {
  const floor = Math.floor(value);
  const fraction = value - floor;
  if (fraction < 0.5) return floor;
  if (fraction > 0.5) return floor + 1;
  return floor % 2 === 0 ? floor : floor + 1;
}

export function scaledMetric(reference: number, step: number): number {
  if (reference <= 0) return reference;
  return Math.max(1, roundToEven(reference * zoomFactor(step)));
}

function measure(step: number) {
  const px = (reference: number) => scaledMetric(reference, step);
  const sizes = {
    remoteRow: px(40),
    searchRow: px(22),
    searchHeader: px(28),
    fileRow: px(36),
    fileHeader: px(28),
    fileIcon: px(30),
    fileSizeColumn: px(76),
    fileModifiedColumn: px(124),
    chromeRow: px(28),
    menuRow: px(18),
    toolbarRow: px(30),
    layoutMargin: px(8),
    layoutSpacing: px(5),
    remotePaneWidth: px(540),
    singleWindowWidth: px(1080),
    browserWidth: px(540),
    browserMinHeight: px(240),
    purchaseRow: px(36),
  };
  const gap = px(4), listBorder = px(2), searchField = px(28), statusRow = px(26);
  // From the top of the window: menu bar, toolbar, search field, list.
  const remoteCardTop = sizes.layoutMargin + sizes.menuRow + gap + sizes.toolbarRow + gap + searchField + gap + listBorder;
  return {
    ...sizes,
    remoteCardTop,
    /** Everything in the remote pane except the cards. */
    remoteChrome: remoteCardTop + listBorder + gap + sizes.toolbarRow + sizes.layoutMargin,
    /** Everything in the file browser except the rows. */
    browserChrome: 2 * sizes.layoutMargin + 3 * sizes.toolbarRow + searchField + sizes.fileHeader + statusRow + 6 * sizes.layoutSpacing,
  };
}

const measured = new Map<number, ReturnType<typeof measure>>();

export function metricsAt(step: number): ReturnType<typeof measure> {
  const allowed = Math.min(MAX_ZOOM_STEP, Math.max(MIN_ZOOM_STEP, step));
  let metrics = measured.get(allowed);
  if (!metrics) measured.set(allowed, metrics = measure(allowed));
  return metrics;
}

export function applyMetricVariables(step: number): void {
  const metrics = metricsAt(step);
  const root = document.documentElement.style;
  for (const [name, value] of Object.entries(metrics)) {
    root.setProperty(`--${name.replace(/[A-Z]/g, letter => `-${letter.toLowerCase()}`)}`, `${value}px`);
  }
}
