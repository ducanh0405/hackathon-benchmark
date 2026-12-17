import { useMemo } from "react";
import type { PieceCatalogItem, Point2D } from "@gltech/shared";
import { Panel } from "../../components/ui/Primitives.js";
import { fmt, type Dictionary } from "../../i18n/index.js";

interface PieceCatalogGridProps {
  t: Dictionary;
  items: PieceCatalogItem[];
  setAreaMm2: number;
  selectedPieceId: string | null;
  onSelectPieceId: (pieceId: string) => void;
}

function formatDimMm(value: number): string {
  return Math.abs(value - Math.round(value)) < 0.05
    ? String(Math.round(value))
    : value.toFixed(1);
}

function centerPolygonPoints(vertices: Point2D[]): string {
  if (vertices.length === 0) return "";
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const [x, y] of vertices) {
    if (x < minX) minX = x;
    if (y < minY) minY = y;
    if (x > maxX) maxX = x;
    if (y > maxY) maxY = y;
  }
  const cx = (minX + maxX) * 0.5;
  const cy = (minY + maxY) * 0.5;
  return vertices
    .map(([x, y]) => `${(x - cx).toFixed(3)},${(-(y - cy)).toFixed(3)}`)
    .join(" ");
}

/**
 * Renders every piece type in one set at a shared true physical scale.
 */
export function PieceCatalogGrid({
  t,
  items,
  setAreaMm2,
  selectedPieceId,
  onSelectPieceId,
}: PieceCatalogGridProps) {
  const { totalPieces, maxW, maxH } = useMemo(() => {
    let count = 0;
    let w = 1;
    let h = 1;
    for (const item of items) {
      count += item.quantity;
      if (item.widthMm > w) w = item.widthMm;
      if (item.heightMm > h) h = item.heightMm;
    }
    return {
      totalPieces: count,
      maxW: w * 1.12,
      maxH: h * 1.12,
    };
  }, [items]);

  const areaM2 = (setAreaMm2 / 1_000_000).toFixed(4);
  const viewBox = `${(-maxW * 0.5).toFixed(3)} ${(-maxH * 0.5).toFixed(3)} ${maxW.toFixed(3)} ${maxH.toFixed(3)}`;

  return (
    <Panel className="p-4">
      <div className="mb-3 flex flex-wrap items-baseline justify-between gap-2">
        <div className="flex flex-wrap items-baseline gap-1.5 text-sm">
          <h2 className="font-semibold text-[var(--fg)]">{t.inspector.pieceCatalogTitle}</h2>
          <span className="font-mono-num text-xs font-medium text-[var(--primary)]">
            ({fmt(t.inspector.pieceCatalogMeta, {
              types: items.length,
              pieces: totalPieces,
              areaM2,
            })})
          </span>
        </div>
        <span className="text-xs text-[var(--fg-subtle)]">{t.inspector.pieceCatalogScaleHint}</span>
      </div>

      <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4 md:grid-cols-5 xl:grid-cols-7">
        {items.map((item) => {
          const isSelected = selectedPieceId === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectPieceId(item.id)}
              aria-pressed={isSelected}
              className={`flex cursor-pointer flex-col justify-between rounded-lg border bg-[var(--surface)] p-2.5 text-left transition-colors hover:border-[var(--primary)] ${
                isSelected
                  ? "border-[var(--primary)] ring-1 ring-[var(--primary)]"
                  : "border-[var(--border)]"
              }`}
            >
              <div className="flex items-center justify-between gap-1">
                <span className="truncate font-mono-num text-xs font-semibold text-[var(--fg)]">
                  {item.id}
                </span>
                <span className="shrink-0 rounded bg-[var(--primary-soft)] px-1.5 py-0.5 font-mono-num text-[11px] font-semibold text-[var(--primary)]">
                  ×{item.quantity}
                </span>
              </div>

              <div className="my-2 flex h-14 w-full items-center justify-center">
                <svg
                  viewBox={viewBox}
                  preserveAspectRatio="xMidYMid meet"
                  className="h-full w-full overflow-visible"
                  aria-hidden="true"
                >
                  {item.kind === "polygon" && item.vertices ? (
                    <polygon
                      points={centerPolygonPoints(item.vertices)}
                      fill="var(--primary-soft)"
                      stroke="var(--primary)"
                      strokeWidth={1.5}
                      strokeLinejoin="round"
                      vectorEffect="non-scaling-stroke"
                    />
                  ) : item.kind === "circle" && item.radius ? (
                    <circle
                      cx={0}
                      cy={0}
                      r={item.radius}
                      fill="var(--primary-soft)"
                      stroke="var(--primary)"
                      strokeWidth={1.5}
                      vectorEffect="non-scaling-stroke"
                    />
                  ) : null}
                </svg>
              </div>

              <div className="text-center font-mono-num text-[11px] text-[var(--fg-subtle)]">
                {formatDimMm(item.widthMm)}×{formatDimMm(item.heightMm)} mm
              </div>
            </button>
          );
        })}
      </div>
    </Panel>
  );
}
