import type { Point2D, NormalizedPiece } from "@gltech/shared";

export interface SheetViewport {
  scale: number;
  offsetX: number;
  offsetY: number;
  canvasWidth: number;
  canvasHeight: number;
}

/**
 * Convert bottom-left world coordinates (mm, +Y up) to top-left Canvas coordinates (px, +Y down).
 */
export function worldToScreen(pt: Point2D, vp: SheetViewport): Point2D {
  return [vp.offsetX + pt[0] * vp.scale, vp.offsetY - pt[1] * vp.scale];
}

/**
 * Convert top-left Canvas coordinates (px, +Y down) back to bottom-left world coordinates (mm, +Y up).
 */
export function screenToWorld(pt: Point2D, vp: SheetViewport): Point2D {
  return [(pt[0] - vp.offsetX) / vp.scale, (vp.offsetY - pt[1]) / vp.scale];
}

export function fitViewportToSheet(
  sheetL: number,
  sheetW: number,
  canvasWidth: number,
  canvasHeight: number,
  paddingPx = 44,
): SheetViewport {
  const usableW = Math.max(40, canvasWidth - paddingPx * 2);
  const usableH = Math.max(40, canvasHeight - paddingPx * 2);
  const scale = Math.min(usableW / Math.max(1, sheetL), usableH / Math.max(1, sheetW));
  const renderedW = sheetL * scale;
  const renderedH = sheetW * scale;
  const offsetX = (canvasWidth - renderedW) * 0.5 + 10;
  const offsetY = (canvasHeight + renderedH) * 0.5 - 8;
  return { scale, offsetX, offsetY, canvasWidth, canvasHeight };
}

export function zoomViewportAroundPoint(
  vp: SheetViewport,
  screenPt: Point2D,
  factor: number,
): SheetViewport {
  const worldBefore = screenToWorld(screenPt, vp);
  const nextScale = Math.max(0.02, Math.min(40, vp.scale * factor));
  const nextOffsetX = screenPt[0] - worldBefore[0] * nextScale;
  const nextOffsetY = screenPt[1] + worldBefore[1] * nextScale;
  return {
    ...vp,
    scale: nextScale,
    offsetX: nextOffsetX,
    offsetY: nextOffsetY,
  };
}

function pointInPoly(pt: Point2D, verts: Point2D[]): boolean {
  let inside = false;
  for (let i = 0, j = verts.length - 1; i < verts.length; j = i++) {
    const [xi, yi] = verts[i];
    const [xj, yj] = verts[j];
    const hit =
      yi > pt[1] !== yj > pt[1] && pt[0] < ((xj - xi) * (pt[1] - yi)) / (yj - yi) + xi;
    if (hit) inside = !inside;
  }
  return inside;
}

export function hitTestPiece(
  worldPt: Point2D,
  pieces: NormalizedPiece[],
  hiddenSets?: Set<number>,
): NormalizedPiece | null {
  for (let i = pieces.length - 1; i >= 0; i--) {
    const p = pieces[i];
    if (hiddenSets?.has(p.setId)) continue;
    if (
      worldPt[0] < p.bbox.minX ||
      worldPt[0] > p.bbox.maxX ||
      worldPt[1] < p.bbox.minY ||
      worldPt[1] > p.bbox.maxY
    ) {
      continue;
    }
    if (p.kind === "circle" && p.center && p.radius !== undefined) {
      if (Math.hypot(worldPt[0] - p.center[0], worldPt[1] - p.center[1]) <= p.radius) {
        return p;
      }
    } else if (p.kind === "polygon" && p.vertices && pointInPoly(worldPt, p.vertices)) {
      return p;
    }
  }
  return null;
}
