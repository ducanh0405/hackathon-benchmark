import type { DefectRect, InspectedLayout, NormalizedPiece, ToolpathRoute } from "@gltech/shared";
import { useEffect, useRef, useState } from "react";
import {
  fitViewportToSheet,
  hitTestPiece,
  screenToWorld,
  type SheetViewport,
  worldToScreen,
  zoomViewportAroundPoint,
} from "./viewport.js";

export const SET_PALETTE = [
  "#93C5FD",
  "#A7F3D0",
  "#CBD5E1",
  "#BFDBFE",
  "#99F6E4",
  "#C7D2FE",
  "#BAE6FD",
  "#D1FAE5",
];

const PIECE_PALETTE = [
  "#93C5FD",
  "#FDE68A",
  "#A7F3D0",
  "#C7D2FE",
  "#FBCFE8",
  "#99F6E4",
  "#DDD6FE",
  "#FED7AA",
];

export interface NestingCanvasProps {
  layout: InspectedLayout;
  colorMode: "set" | "piece";
  showGrid: boolean;
  showGapOverlay: boolean;
  hiddenSets: Set<number>;
  selectedPieceIndex: number | null;
  onSelectPiece: (piece: NormalizedPiece | null) => void;
  viewport: SheetViewport | null;
  onViewportChange: (vp: SheetViewport) => void;
  autoFit?: boolean;
  canvasRefOut?: React.RefObject<HTMLCanvasElement | null>;
  darkMode: boolean;
  defects?: DefectRect[];
  drawDefects?: boolean;
  onAddDefect?: (defect: DefectRect) => void;
  toolpathRoute?: ToolpathRoute | null;
  toolpathHome?: [number, number];
}

function drawDefect(ctx: CanvasRenderingContext2D, viewport: SheetViewport, defect: DefectRect) {
  const [left, top] = worldToScreen([defect.x, defect.y + defect.h], viewport);
  const [right, bottom] = worldToScreen([defect.x + defect.w, defect.y], viewport);
  const width = right - left;
  const height = bottom - top;

  ctx.save();
  ctx.beginPath();
  ctx.rect(left, top, width, height);
  ctx.clip();
  ctx.fillStyle = "rgba(248, 113, 113, 0.24)";
  ctx.fillRect(left, top, width, height);
  ctx.strokeStyle = "rgba(220, 38, 38, 0.75)";
  ctx.lineWidth = 1;
  for (let x = left - height; x < right; x += 8) {
    ctx.beginPath();
    ctx.moveTo(x, bottom);
    ctx.lineTo(x + height, top);
    ctx.stroke();
  }
  ctx.restore();
  ctx.strokeStyle = "#DC2626";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(left, top, width, height);
}

function clampPointToSheet(point: [number, number], sheetL: number, sheetW: number): [number, number] {
  return [Math.max(0, Math.min(sheetL, point[0])), Math.max(0, Math.min(sheetW, point[1]))];
}

export function NestingCanvas({
  layout,
  colorMode,
  showGrid,
  showGapOverlay,
  hiddenSets,
  selectedPieceIndex,
  onSelectPiece,
  viewport,
  onViewportChange,
  autoFit = true,
  canvasRefOut,
  darkMode,
  defects = [],
  drawDefects = false,
  onAddDefect,
  toolpathRoute = null,
  toolpathHome = [0, 0],
}: NestingCanvasProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const internalCanvasRef = useRef<HTMLCanvasElement>(null);
  const canvasRef = canvasRefOut ?? internalCanvasRef;
  const [hoveredPieceIndex, setHoveredPieceIndex] = useState<number | null>(null);
  const [draftDefect, setDraftDefect] = useState<DefectRect | null>(null);
  const drawingRef = useRef<{
    pointerId: number;
    start: [number, number];
    viewport: SheetViewport;
  } | null>(null);
  const [hoverInfo, setHoverInfo] = useState<{
    piece: NormalizedPiece | null;
    worldX: number;
    worldY: number;
  } | null>(null);

  const dragRef = useRef<{
    active: boolean;
    moved: boolean;
    startX: number;
    startY: number;
    origOffsetX: number;
    origOffsetY: number;
  }>({
    active: false,
    moved: false,
    startX: 0,
    startY: 0,
    origOffsetX: 0,
    origOffsetY: 0,
  });
  const pointersRef = useRef<Map<number, { x: number; y: number }>>(new Map());
  const pinchDistRef = useRef<number | null>(null);

  // React's onWheel is passive, so preventDefault there cannot stop the page from scrolling
  // (or the browser from zooming on Ctrl+wheel / trackpad pinch). Bind a non-passive listener.
  const wheelStateRef = useRef({ viewport, onViewportChange });
  wheelStateRef.current = { viewport, onViewportChange };
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const onWheel = (e: WheelEvent) => {
      if (drawingRef.current) {
        e.preventDefault();
        return;
      }
      const { viewport: vp, onViewportChange: change } = wheelStateRef.current;
      if (!vp) return;
      e.preventDefault();
      const rect = canvas.getBoundingClientRect();
      const deltaPx = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
      // Proportional zoom: one mouse notch (~100px) ≈ 1.16×; trackpad pinch (ctrlKey) stays smooth.
      const factor = Math.exp(-deltaPx * (e.ctrlKey ? 0.01 : 0.0015));
      change(zoomViewportAroundPoint(vp, [e.clientX - rect.left, e.clientY - rect.top], factor));
    };
    canvas.addEventListener("wheel", onWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", onWheel);
  }, [canvasRef]);

  useEffect(() => {
    if (!autoFit) return;
    const el = containerRef.current;
    if (!el) return;
    const updateSize = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;
      if (
        !viewport ||
        Math.abs(viewport.canvasWidth - rect.width) > 2 ||
        Math.abs(viewport.canvasHeight - rect.height) > 2
      ) {
        onViewportChange(fitViewportToSheet(layout.sheetL, layout.sheetW, rect.width, rect.height));
      }
    };
    updateSize();
    const obs = new ResizeObserver(updateSize);
    obs.observe(el);
    return () => obs.disconnect();
  }, [autoFit, layout.sheetL, layout.sheetW, viewport, onViewportChange]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !viewport) return;
    const dpr = window.devicePixelRatio || 1;
    const targetW = Math.round(viewport.canvasWidth * dpr);
    const targetH = Math.round(viewport.canvasHeight * dpr);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, targetW, targetH);
    ctx.save();
    ctx.scale(dpr, dpr);

    const bg = darkMode ? "#0B1120" : "#F8FAFC";
    const sheetFill = darkMode ? "#0F172A" : "#FFFFFF";
    const sheetStroke = darkMode ? "#64748B" : "#0F172A";
    const gridStroke = darkMode ? "rgba(148,163,184,0.14)" : "rgba(15,23,42,0.08)";
    const rulerInk = darkMode ? "#94A3B8" : "#475569";
    const pieceStroke = darkMode ? "#CBD5E1" : "#334155";
    const primaryAccent = darkMode ? "#60A5FA" : "#1E40AF";

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, viewport.canvasWidth, viewport.canvasHeight);

    const [x0, yTop] = worldToScreen([0, layout.sheetW], viewport);
    const [xRight, yBot] = worldToScreen([layout.sheetL, 0], viewport);
    const sheetScreenW = xRight - x0;
    const sheetScreenH = yBot - yTop;

    ctx.fillStyle = sheetFill;
    ctx.fillRect(x0, yTop, sheetScreenW, sheetScreenH);

    if (showGrid) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(x0, yTop, sheetScreenW, sheetScreenH);
      ctx.clip();
      ctx.strokeStyle = gridStroke;
      ctx.lineWidth = 1;
      for (let gx = 100; gx < layout.sheetL; gx += 100) {
        const [sx] = worldToScreen([gx, 0], viewport);
        ctx.beginPath();
        ctx.moveTo(sx, yTop);
        ctx.lineTo(sx, yBot);
        ctx.stroke();
      }
      for (let gy = 100; gy < layout.sheetW; gy += 100) {
        const [, sy] = worldToScreen([0, gy], viewport);
        ctx.beginPath();
        ctx.moveTo(x0, sy);
        ctx.lineTo(xRight, sy);
        ctx.stroke();
      }
      ctx.restore();
    }

    for (const defect of defects) drawDefect(ctx, viewport, defect);
    if (draftDefect) drawDefect(ctx, viewport, draftDefect);

    if (layout.usedLengthMm > 0 && layout.usedLengthMm < layout.sheetL) {
      const [usedX] = worldToScreen([layout.usedLengthMm, 0], viewport);
      const visLeft = Math.max(0, usedX);
      const visRight = Math.min(viewport.canvasWidth, xRight);
      const visTop = Math.max(0, yTop);
      const visBot = Math.min(viewport.canvasHeight, yBot);
      if (visRight > visLeft && visBot > visTop) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(visLeft, visTop, visRight - visLeft, visBot - visTop);
        ctx.clip();
        ctx.strokeStyle = darkMode ? "rgba(148,163,184,0.16)" : "rgba(100,116,139,0.16)";
        ctx.lineWidth = 1;
        const visH = visBot - visTop;
        const startX = Math.floor((visLeft - visH) / 10) * 10;
        for (let hx = startX; hx < visRight + visH; hx += 10) {
          ctx.beginPath();
          ctx.moveTo(hx, visBot);
          ctx.lineTo(hx + visH, visTop);
          ctx.stroke();
        }
        ctx.restore();
      }
    }

    const pieceIdsSeen = new Map<string, number>();
    let pieceColorCounter = 0;

    for (const p of layout.pieces) {
      if (hiddenSets.has(p.setId)) continue;
      if (!pieceIdsSeen.has(p.pieceId)) {
        pieceIdsSeen.set(p.pieceId, pieceColorCounter++);
      }
      const colorIdx =
        colorMode === "set" ? Math.max(0, p.setId - 1) : (pieceIdsSeen.get(p.pieceId) ?? 0);
      const baseFill =
        colorMode === "set"
          ? SET_PALETTE[colorIdx % SET_PALETTE.length]
          : PIECE_PALETTE[colorIdx % PIECE_PALETTE.length];
      const isSelected = selectedPieceIndex === p.index;
      const isHovered = hoveredPieceIndex === p.index;

      ctx.beginPath();
      if (p.kind === "polygon" && p.vertices && p.vertices.length > 0) {
        p.vertices.forEach((v, idx) => {
          const [sx, sy] = worldToScreen(v, viewport);
          if (idx === 0) ctx.moveTo(sx, sy);
          else ctx.lineTo(sx, sy);
        });
        ctx.closePath();
      } else if (p.kind === "circle" && p.center && p.radius !== undefined) {
        const [cx, cy] = worldToScreen(p.center, viewport);
        ctx.arc(cx, cy, p.radius * viewport.scale, 0, Math.PI * 2);
      }

      if (isSelected) {
        ctx.fillStyle = primaryAccent;
        ctx.globalAlpha = 0.85;
        ctx.fill();
        ctx.globalAlpha = 1;
        ctx.strokeStyle = darkMode ? "#EFF6FF" : "#0F172A";
        ctx.lineWidth = 2;
        ctx.stroke();
      } else if (p.outOfBounds) {
        ctx.fillStyle = "rgba(185, 28, 28, 0.35)";
        ctx.fill();
        ctx.strokeStyle = "#B91C1C";
        ctx.lineWidth = 1.5;
        ctx.stroke();
      } else {
        ctx.fillStyle = baseFill;
        ctx.globalAlpha = isHovered ? 0.95 : darkMode ? 0.65 : 0.78;
        ctx.fill();
        ctx.globalAlpha = 1;
        ctx.strokeStyle = isHovered ? primaryAccent : pieceStroke;
        ctx.lineWidth = isHovered ? 1.8 : 0.9;
        ctx.stroke();
      }
    }

    if (toolpathRoute) {
      ctx.save();
      ctx.strokeStyle = "#E11D48";
      ctx.fillStyle = "#F59E0B";
      ctx.lineWidth = 1.8;
      ctx.setLineDash([7, 5]);
      if (toolpathRoute.start_point) {
        const home = worldToScreen(toolpathHome, viewport);
        const start = worldToScreen([toolpathRoute.start_point.x, toolpathRoute.start_point.y], viewport);
        ctx.strokeStyle = "#16A34A";
        ctx.lineWidth = 1.2;
        ctx.setLineDash([4, 4]);
        ctx.beginPath(); ctx.moveTo(home[0], home[1]); ctx.lineTo(start[0], start[1]); ctx.stroke();
        const angle = Math.atan2(start[1] - home[1], start[0] - home[0]);
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.moveTo(start[0], start[1]);
        ctx.lineTo(start[0] - 7 * Math.cos(angle - Math.PI / 6), start[1] - 7 * Math.sin(angle - Math.PI / 6));
        ctx.moveTo(start[0], start[1]);
        ctx.lineTo(start[0] - 7 * Math.cos(angle + Math.PI / 6), start[1] - 7 * Math.sin(angle + Math.PI / 6));
        ctx.stroke();
      }
      ctx.strokeStyle = "#E11D48";
      ctx.lineWidth = 1.8;
      ctx.setLineDash([7, 5]);
      const routePoints: [number, number][] = toolpathRoute.start_point
        ? [[toolpathRoute.start_point.x, toolpathRoute.start_point.y],
          ...toolpathRoute.rapid_segments.map((segment) => segment.to)]
        : [];
      if (routePoints.length > 1) {
        ctx.beginPath();
        const first = worldToScreen(routePoints[0], viewport);
        ctx.moveTo(first[0], first[1]);
        for (const point of routePoints.slice(1)) {
          const [x, y] = worldToScreen(point, viewport);
          ctx.lineTo(x, y);
        }
        ctx.stroke();
      }
      for (const move of toolpathRoute.rapid_segments) {
        const start = worldToScreen(move.from, viewport);
        const end = worldToScreen(move.to, viewport);
        const angle = Math.atan2(end[1] - start[1], end[0] - start[0]);
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.moveTo(end[0], end[1]);
        ctx.lineTo(end[0] - 7 * Math.cos(angle - Math.PI / 6), end[1] - 7 * Math.sin(angle - Math.PI / 6));
        ctx.moveTo(end[0], end[1]);
        ctx.lineTo(end[0] - 7 * Math.cos(angle + Math.PI / 6), end[1] - 7 * Math.sin(angle + Math.PI / 6));
        ctx.stroke();
      }
      if (toolpathRoute.cut_order.length <= 100) {
        ctx.fillStyle = darkMode ? "#FDE68A" : "#92400E";
        ctx.font = '600 9px "JetBrains Mono", Consolas, monospace';
        routePoints.forEach((point, index) => {
          const [x, y] = worldToScreen(point, viewport);
          ctx.fillText(String(index + 1), x + 5, y - 5);
        });
      }
      if (toolpathRoute.start_point) {
        const [sx, sy] = worldToScreen([toolpathRoute.start_point.x, toolpathRoute.start_point.y], viewport);
        ctx.setLineDash([]);
        ctx.fillStyle = "#16A34A";
        ctx.strokeStyle = "#14532D";
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        for (let i = 0; i < 10; i++) {
          const radius = i % 2 === 0 ? 10 : 4.5;
          const angle = -Math.PI / 2 + i * Math.PI / 5;
          const x = sx + radius * Math.cos(angle); const y = sy + radius * Math.sin(angle);
          if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
        }
        ctx.closePath(); ctx.fill(); ctx.stroke();
        ctx.fillStyle = "#166534";
        ctx.font = '700 11px "JetBrains Mono", Consolas, monospace';
        ctx.fillText("Start", sx + 11, sy - 8);
      }
      if (toolpathRoute.end_point) {
        const [ex, ey] = worldToScreen([toolpathRoute.end_point.x, toolpathRoute.end_point.y], viewport);
        ctx.fillStyle = "#DC2626";
        ctx.strokeStyle = "#7F1D1D";
        ctx.lineWidth = 1.5;
        ctx.fillRect(ex - 5, ey - 5, 10, 10);
        ctx.strokeRect(ex - 5, ey - 5, 10, 10);
        ctx.fillStyle = "#991B1B";
        ctx.font = '700 11px "JetBrains Mono", Consolas, monospace';
        ctx.fillText("End", ex + 8, ey - 7);
      }
      ctx.restore();
    }

    ctx.strokeStyle = sheetStroke;
    ctx.lineWidth = 1.5;
    ctx.strokeRect(x0, yTop, sheetScreenW, sheetScreenH);

    if (layout.usedLengthMm > 0) {
      const [usedX] = worldToScreen([layout.usedLengthMm, 0], viewport);
      ctx.save();
      ctx.strokeStyle = primaryAccent;
      ctx.lineWidth = 1.4;
      ctx.setLineDash([5, 4]);
      ctx.beginPath();
      ctx.moveTo(usedX, yTop - 8);
      ctx.lineTo(usedX, yBot);
      ctx.stroke();
      ctx.restore();

      ctx.fillStyle = primaryAccent;
      ctx.font = '600 11px "JetBrains Mono", Consolas, monospace';
      ctx.fillText(
        `used_length: ${layout.usedLengthMm.toFixed(1)} mm`,
        Math.max(x0 + 4, Math.min(usedX + 4, xRight - 145)),
        Math.max(14, yTop - 10),
      );
    }

    if (showGapOverlay && layout.warnings.length > 0) {
      for (const w of layout.warnings.slice(0, 40)) {
        if (hiddenSets.has(w.setA) || hiddenSets.has(w.setB)) continue;
        const [ax, ay] = worldToScreen(w.pointA, viewport);
        const [bx, by] = worldToScreen(w.pointB, viewport);
        const color = w.severity === "violation" ? "#DC2626" : "#D97706";
        ctx.strokeStyle = color;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(bx, by);
        ctx.stroke();

        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(ax, ay, 3, 0, Math.PI * 2);
        ctx.arc(bx, by, 3, 0, Math.PI * 2);
        ctx.fill();
      }
    }

    ctx.fillStyle = rulerInk;
    ctx.strokeStyle = rulerInk;
    ctx.lineWidth = 1;
    ctx.font = '500 10.5px "JetBrains Mono", Consolas, monospace';

    const xStep = layout.sheetL <= 1000 ? 100 : 1000;
    for (let gx = 0; gx <= layout.sheetL; gx += xStep) {
      const [sx] = worldToScreen([gx, 0], viewport);
      ctx.beginPath();
      ctx.moveTo(sx, yBot);
      ctx.lineTo(sx, yBot + 5);
      ctx.stroke();
      ctx.textAlign = gx === 0 ? "left" : "center";
      ctx.fillText(String(gx), sx, yBot + 17);
    }

    const yStep = layout.sheetW <= 500 ? 100 : 500;
    for (let gy = 0; gy <= layout.sheetW; gy += yStep) {
      const [, sy] = worldToScreen([0, gy], viewport);
      ctx.beginPath();
      ctx.moveTo(x0 - 5, sy);
      ctx.lineTo(x0, sy);
      ctx.stroke();
      ctx.textAlign = "right";
      ctx.fillText(String(gy), x0 - 8, sy + 3);
    }

    ctx.fillStyle = primaryAccent;
    ctx.beginPath();
    ctx.arc(x0, yBot, 3.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.textAlign = "right";
    ctx.fillText("(0, 0)", x0 - 6, yBot + 17);

    ctx.restore();
  }, [
    layout,
    viewport,
    colorMode,
    showGrid,
    showGapOverlay,
    hiddenSets,
    selectedPieceIndex,
    hoveredPieceIndex,
    defects,
    draftDefect,
    toolpathRoute,
    darkMode,
    canvasRef,
  ]);

  return (
    <div ref={containerRef} className="relative h-full w-full select-none overflow-hidden">
      <canvas
        ref={canvasRef}
        className={`block h-full w-full touch-none ${drawDefects ? "cursor-crosshair" : "cursor-grab active:cursor-grabbing"}`}
        onPointerDown={(e) => {
          if (!viewport) return;
          if (e.pointerType === "mouse" && e.button !== 0) return;
          if (drawingRef.current) return;
          try {
            e.currentTarget.setPointerCapture?.(e.pointerId);
          } catch {
            // Ignore synthetic pointer events without active capture target.
          }
          const rect = e.currentTarget.getBoundingClientRect();
          const sx = e.clientX - rect.left;
          const sy = e.clientY - rect.top;
          if (drawDefects) {
            const start = clampPointToSheet(
              screenToWorld([sx, sy], viewport),
              layout.sheetL,
              layout.sheetW,
            );
            drawingRef.current = { pointerId: e.pointerId, start, viewport };
            setDraftDefect({ x: start[0], y: start[1], w: 0, h: 0 });
            return;
          }
          pointersRef.current.set(e.pointerId, { x: sx, y: sy });

          if (pointersRef.current.size === 1) {
            pinchDistRef.current = null;
            dragRef.current = {
              active: true,
              moved: false,
              startX: sx,
              startY: sy,
              origOffsetX: viewport.offsetX,
              origOffsetY: viewport.offsetY,
            };
          } else if (pointersRef.current.size === 2) {
            const pts = Array.from(pointersRef.current.values());
            pinchDistRef.current = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
            dragRef.current.active = false;
            dragRef.current.moved = true;
          }
        }}
        onPointerMove={(e) => {
          if (!viewport) return;
          const rect = e.currentTarget.getBoundingClientRect();
          const sx = e.clientX - rect.left;
          const sy = e.clientY - rect.top;

          if (drawingRef.current?.pointerId === e.pointerId) {
            const { start, viewport: drawingViewport } = drawingRef.current;
            const end = clampPointToSheet(
              screenToWorld([sx, sy], drawingViewport),
              layout.sheetL,
              layout.sheetW,
            );
            setDraftDefect({
              x: Math.min(start[0], end[0]),
              y: Math.min(start[1], end[1]),
              w: Math.abs(end[0] - start[0]),
              h: Math.abs(end[1] - start[1]),
            });
            return;
          }

          if (pointersRef.current.has(e.pointerId)) {
            pointersRef.current.set(e.pointerId, { x: sx, y: sy });
            if (pointersRef.current.size === 2 && pinchDistRef.current !== null) {
              const pts = Array.from(pointersRef.current.values());
              const nextDist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
              const factor = nextDist / Math.max(1, pinchDistRef.current);
              if (Math.abs(factor - 1) > 0.01) {
                const midX = (pts[0].x + pts[1].x) / 2;
                const midY = (pts[0].y + pts[1].y) / 2;
                pinchDistRef.current = nextDist;
                onViewportChange(zoomViewportAroundPoint(viewport, [midX, midY], factor));
              }
              return;
            }
            if (dragRef.current.active && pointersRef.current.size === 1) {
              const dx = sx - dragRef.current.startX;
              const dy = sy - dragRef.current.startY;
              if (Math.abs(dx) > 4 || Math.abs(dy) > 4) {
                dragRef.current.moved = true;
              }
              onViewportChange({
                ...viewport,
                offsetX: dragRef.current.origOffsetX + dx,
                offsetY: dragRef.current.origOffsetY + dy,
              });
              return;
            }
          }

          if (e.pointerType === "mouse") {
            const worldPt: [number, number] = [
              (sx - viewport.offsetX) / viewport.scale,
              (viewport.offsetY - sy) / viewport.scale,
            ];
            const hit = hitTestPiece(worldPt, layout.pieces, hiddenSets);
            const nextIdx = hit ? hit.index : null;
            setHoveredPieceIndex((prevIdx) => (prevIdx === nextIdx ? prevIdx : nextIdx));
            setHoverInfo({ piece: hit, worldX: worldPt[0], worldY: worldPt[1] });
          }
        }}
        onPointerUp={(e) => {
          if (drawingRef.current?.pointerId === e.pointerId) {
            const rect = e.currentTarget.getBoundingClientRect();
            const { start, viewport: drawingViewport } = drawingRef.current;
            const end = clampPointToSheet(
              screenToWorld([e.clientX - rect.left, e.clientY - rect.top], drawingViewport),
              layout.sheetL,
              layout.sheetW,
            );
            const defect = {
              x: Math.min(start[0], end[0]),
              y: Math.min(start[1], end[1]),
              w: Math.abs(end[0] - start[0]),
              h: Math.abs(end[1] - start[1]),
            };
            drawingRef.current = null;
            setDraftDefect(null);
            if (defect.w > 0 && defect.h > 0) onAddDefect?.(defect);
            try {
              e.currentTarget.releasePointerCapture?.(e.pointerId);
            } catch {
              // Ignore when pointer capture was not active.
            }
            return;
          }
          pointersRef.current.delete(e.pointerId);
          try {
            e.currentTarget.releasePointerCapture?.(e.pointerId);
          } catch {
            // Ignore when pointer capture was not active.
          }
          if (pointersRef.current.size < 2) {
            pinchDistRef.current = null;
          }
          const wasMoved = dragRef.current.moved;
          const wasActive = dragRef.current.active;
          dragRef.current.active = false;
          if (wasMoved || !wasActive || !viewport) return;
          const rect = e.currentTarget.getBoundingClientRect();
          const sx = e.clientX - rect.left;
          const sy = e.clientY - rect.top;
          const worldPt: [number, number] = [
            (sx - viewport.offsetX) / viewport.scale,
            (viewport.offsetY - sy) / viewport.scale,
          ];
          onSelectPiece(hitTestPiece(worldPt, layout.pieces, hiddenSets));
        }}
        onPointerCancel={(e) => {
          drawingRef.current = null;
          setDraftDefect(null);
          pointersRef.current.delete(e.pointerId);
          dragRef.current.active = false;
          pinchDistRef.current = null;
          setHoveredPieceIndex(null);
          setHoverInfo(null);
        }}
        onPointerLeave={() => {
          if (!dragRef.current.active && pointersRef.current.size === 0) {
            setHoveredPieceIndex(null);
            setHoverInfo(null);
          }
        }}
      />

      {hoverInfo && (
        <div
          data-testid="canvas-hover-readout"
          className="pointer-events-none absolute bottom-2 right-2 max-w-[calc(100%-16px)] truncate rounded border border-[var(--border-strong)] bg-[var(--surface)]/95 px-2.5 py-1 text-xs font-mono-num text-[var(--fg)]"
        >
          {hoverInfo.piece ? (
            <span>
              Set #{hoverInfo.piece.setId} · {hoverInfo.piece.pieceId} ·{" "}
              {hoverInfo.piece.areaMm2.toFixed(1)} mm² ·{" "}
              {hoverInfo.piece.minGapMm !== null
                ? `gap ${hoverInfo.piece.minGapMm.toFixed(3)} mm · `
                : ""}
            </span>
          ) : null}
          <span className="text-[var(--fg-muted)]">
            ({hoverInfo.worldX.toFixed(1)}, {hoverInfo.worldY.toFixed(1)}) mm
          </span>
        </div>
      )}
    </div>
  );
}
