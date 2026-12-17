import type {
  GapWarning,
  InputInstance,
  InputPieceCircle,
  InputPiecePolygon,
  InspectedLayout,
  InternalSolution,
  NormalizedPiece,
  OfficialSolution,
  PieceCatalogItem,
  Point2D,
} from "@gltech/shared";

const CONTEST_EPSILON = 1e-6;
const CONTEST_CLEARANCE = 1.0;
const TIGHT_THRESHOLD = 1.05;
const GRID_CELL_MM = 100;

export function polygonAreaMm2(vertices: Point2D[]): number {
  let sum = 0;
  for (let i = 0; i < vertices.length; i++) {
    const [ax, ay] = vertices[i];
    const [bx, by] = vertices[(i + 1) % vertices.length];
    sum += ax * by - ay * bx;
  }
  return Math.abs(sum) * 0.5;
}

export function applyRigidTransform(
  localVertices: Point2D[],
  rotationDeg: number,
  translationMm: Point2D,
): Point2D[] {
  const rad = (rotationDeg * Math.PI) / 180;
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  const [tx, ty] = translationMm;
  return localVertices.map(([lx, ly]) => [lx * c - ly * s + tx, lx * s + ly * c + ty]);
}

function pointSegmentDistance(p: Point2D, a: Point2D, b: Point2D): { dist: number; closest: Point2D } {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const lenSq = dx * dx + dy * dy;
  if (lenSq === 0) {
    return { dist: Math.hypot(p[0] - a[0], p[1] - a[1]), closest: a };
  }
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / lenSq));
  const cx = a[0] + t * dx;
  const cy = a[1] + t * dy;
  return { dist: Math.hypot(p[0] - cx, p[1] - cy), closest: [cx, cy] };
}

function segmentsIntersect(a: Point2D, b: Point2D, c: Point2D, d: Point2D): boolean {
  const orient = (p: Point2D, q: Point2D, r: Point2D) =>
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);

  const onSeg = (p: Point2D, q: Point2D, r: Point2D) =>
    r[0] >= Math.min(p[0], q[0]) - 1e-12 &&
    r[0] <= Math.max(p[0], q[0]) + 1e-12 &&
    r[1] >= Math.min(p[1], q[1]) - 1e-12 &&
    r[1] <= Math.max(p[1], q[1]) + 1e-12;

  const o1 = orient(a, b, c);
  const o2 = orient(a, b, d);
  const o3 = orient(c, d, a);
  const o4 = orient(c, d, b);

  if (((o1 > 0 && o2 < 0) || (o1 < 0 && o2 > 0)) && ((o3 > 0 && o4 < 0) || (o3 < 0 && o4 > 0))) {
    return true;
  }
  if (Math.abs(o1) <= 1e-12 && onSeg(a, b, c)) return true;
  if (Math.abs(o2) <= 1e-12 && onSeg(a, b, d)) return true;
  if (Math.abs(o3) <= 1e-12 && onSeg(c, d, a)) return true;
  if (Math.abs(o4) <= 1e-12 && onSeg(c, d, b)) return true;
  return false;
}

export function pointInPolygon(point: Point2D, vertices: Point2D[]): boolean {
  let inside = false;
  for (let i = 0, j = vertices.length - 1; i < vertices.length; j = i++) {
    const [xi, yi] = vertices[i];
    const [xj, yj] = vertices[j];
    const intersect =
      yi > point[1] !== yj > point[1] &&
      point[0] < ((xj - xi) * (point[1] - yi)) / (yj - yi) + xi;
    if (intersect) inside = !inside;
  }
  return inside;
}

function bboxDistance(
  a: NormalizedPiece["bbox"],
  b: NormalizedPiece["bbox"],
): number {
  const dx = Math.max(0, a.minX - b.maxX, b.minX - a.maxX);
  const dy = Math.max(0, a.minY - b.maxY, b.minY - a.maxY);
  return Math.hypot(dx, dy);
}

function pieceDistance(
  a: NormalizedPiece,
  b: NormalizedPiece,
): { dist: number; pointA: Point2D; pointB: Point2D } {
  if (a.kind === "circle" && b.kind === "circle" && a.center && b.center) {
    const dx = b.center[0] - a.center[0];
    const dy = b.center[1] - a.center[1];
    const centerDist = Math.hypot(dx, dy);
    const ra = a.radius ?? 0;
    const rb = b.radius ?? 0;
    const dist = Math.max(0, centerDist - ra - rb);
    const ux = centerDist > 0 ? dx / centerDist : 1;
    const uy = centerDist > 0 ? dy / centerDist : 0;
    return {
      dist,
      pointA: [a.center[0] + ux * ra, a.center[1] + uy * ra],
      pointB: [b.center[0] - ux * rb, b.center[1] - uy * rb],
    };
  }

  if (a.kind === "polygon" && b.kind === "polygon" && a.vertices && b.vertices) {
    if (pointInPolygon(b.vertices[0], a.vertices) || pointInPolygon(a.vertices[0], b.vertices)) {
      return { dist: 0, pointA: a.vertices[0], pointB: b.vertices[0] };
    }
    let bestDist = Number.POSITIVE_INFINITY;
    let bestA: Point2D = a.vertices[0];
    let bestB: Point2D = b.vertices[0];

    for (let i = 0; i < a.vertices.length; i++) {
      const a0 = a.vertices[i];
      const a1 = a.vertices[(i + 1) % a.vertices.length];
      for (let j = 0; j < b.vertices.length; j++) {
        const b0 = b.vertices[j];
        const b1 = b.vertices[(j + 1) % b.vertices.length];
        if (segmentsIntersect(a0, a1, b0, b1)) {
          return { dist: 0, pointA: a0, pointB: b0 };
        }
        const d1 = pointSegmentDistance(a0, b0, b1);
        if (d1.dist < bestDist) {
          bestDist = d1.dist;
          bestA = a0;
          bestB = d1.closest;
        }
        const d2 = pointSegmentDistance(b0, a0, a1);
        if (d2.dist < bestDist) {
          bestDist = d2.dist;
          bestA = d2.closest;
          bestB = b0;
        }
      }
    }
    return { dist: bestDist, pointA: bestA, pointB: bestB };
  }

  const poly = a.kind === "polygon" ? a : b;
  const circ = a.kind === "circle" ? a : b;
  const verts = poly.vertices!;
  const center = circ.center!;
  const radius = circ.radius ?? 0;

  if (pointInPolygon(center, verts)) {
    return { dist: 0, pointA: center, pointB: center };
  }
  let bestDist = Number.POSITIVE_INFINITY;
  let polyPt: Point2D = verts[0];
  for (let i = 0; i < verts.length; i++) {
    const res = pointSegmentDistance(center, verts[i], verts[(i + 1) % verts.length]);
    if (res.dist < bestDist) {
      bestDist = res.dist;
      polyPt = res.closest;
    }
  }
  const gap = Math.max(0, bestDist - radius);
  const dx = polyPt[0] - center[0];
  const dy = polyPt[1] - center[1];
  const len = Math.hypot(dx, dy);
  const circPt: Point2D =
    len > 0 ? [center[0] + (dx / len) * radius, center[1] + (dy / len) * radius] : center;
  return a.kind === "polygon"
    ? { dist: gap, pointA: polyPt, pointB: circPt }
    : { dist: gap, pointA: circPt, pointB: polyPt };
}

function computeBbox(vertices?: Point2D[], center?: Point2D, radius = 0): NormalizedPiece["bbox"] {
  if (vertices && vertices.length > 0) {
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
    return { minX, minY, maxX, maxY };
  }
  const [cx, cy] = center ?? [0, 0];
  return { minX: cx - radius, minY: cy - radius, maxX: cx + radius, maxY: cy + radius };
}

function estimatePolygonRotationDeg(orig: Point2D[], placed: Point2D[]): number {
  if (orig.length < 2 || placed.length < 2) return 0;
  const dx0 = orig[1][0] - orig[0][0];
  const dy0 = orig[1][1] - orig[0][1];
  const dx1 = placed[1][0] - placed[0][0];
  const dy1 = placed[1][1] - placed[0][1];
  if ((dx0 === 0 && dy0 === 0) || (dx1 === 0 && dy1 === 0)) return 0;
  let deg = ((Math.atan2(dy1, dx1) - Math.atan2(dy0, dx0)) * 180) / Math.PI;
  if (deg < 0) deg += 360;
  return Number(deg.toFixed(4));
}

export function inspectLayoutData(
  instance: InputInstance,
  solutionRaw: OfficialSolution | InternalSolution,
  meta: { id?: string; label?: string } = {},
): InspectedLayout {
  if (
    !instance ||
    typeof instance !== "object" ||
    !Number.isFinite(instance.L) ||
    instance.L <= 0 ||
    !Number.isFinite(instance.W) ||
    instance.W <= 0 ||
    !Array.isArray(instance.pieces)
  ) {
    throw new Error("Input instance must contain positive L, W and a pieces array");
  }
  if (!solutionRaw || typeof solutionRaw !== "object") {
    throw new Error("Solution payload must be a JSON object");
  }
  const isOfficial = "placements" in solutionRaw && Array.isArray(solutionRaw.placements);
  if (!isOfficial && (!("sets" in solutionRaw) || !Array.isArray(solutionRaw.sets))) {
    throw new Error("Solution JSON must contain placements[] (official) or sets[] (internal)");
  }

  const pieceMap = new Map(instance.pieces.map((p) => [p.id, p]));
  const pieceCatalog: PieceCatalogItem[] = [];
  let setAreaMm2 = 0;
  for (const p of instance.pieces) {
    if ("vertices" in p && Array.isArray(p.vertices)) {
      const areaMm2 = polygonAreaMm2(p.vertices);
      const bbox = computeBbox(p.vertices);
      setAreaMm2 += areaMm2 * p.quantity;
      pieceCatalog.push({
        id: p.id,
        quantity: p.quantity,
        kind: "polygon",
        vertices: p.vertices,
        widthMm: Math.max(0, bbox.maxX - bbox.minX),
        heightMm: Math.max(0, bbox.maxY - bbox.minY),
        areaMm2,
      });
    } else if ("radius" in p && Number.isFinite(p.radius)) {
      const areaMm2 = Math.PI * p.radius * p.radius;
      const diameter = p.radius * 2;
      setAreaMm2 += areaMm2 * p.quantity;
      pieceCatalog.push({
        id: p.id,
        quantity: p.quantity,
        kind: "circle",
        radius: p.radius,
        widthMm: diameter,
        heightMm: diameter,
        areaMm2,
      });
    }
  }

  const format: "official" | "internal" = isOfficial ? "official" : "internal";
  const pieces: NormalizedPiece[] = [];
  const setIds = new Set<number>();
  const setPieceCounts = new Map<number, Map<string, number>>();
  let unknownPieceCount = 0;

  const recordSetPiece = (setId: number, pieceId: string) => {
    let counts = setPieceCounts.get(setId);
    if (!counts) {
      counts = new Map<string, number>();
      setPieceCounts.set(setId, counts);
    }
    counts.set(pieceId, (counts.get(pieceId) ?? 0) + 1);
  };

  if (isOfficial) {
    const sol = solutionRaw as OfficialSolution;
    sol.placements.forEach((pl) => {
      setIds.add(pl.set_id);
      recordSetPiece(pl.set_id, pl.piece_id);
      const spec = pieceMap.get(pl.piece_id);
      if (!spec) unknownPieceCount++;
      if ("vertices" in pl && Array.isArray(pl.vertices) && pl.vertices.length >= 3) {
        const bbox = computeBbox(pl.vertices);
        const outOfBounds =
          bbox.minX < -CONTEST_EPSILON ||
          bbox.minY < -CONTEST_EPSILON ||
          bbox.maxX > instance.L + CONTEST_EPSILON ||
          bbox.maxY > instance.W + CONTEST_EPSILON;
        const origVerts =
          spec && "vertices" in spec && Array.isArray(spec.vertices) && spec.vertices.length > 0
            ? (spec as InputPiecePolygon).vertices
            : pl.vertices;
        pieces.push({
          index: pieces.length,
          setId: pl.set_id,
          pieceId: pl.piece_id,
          kind: "polygon",
          vertices: pl.vertices,
          areaMm2: polygonAreaMm2(pl.vertices),
          rotationDeg: estimatePolygonRotationDeg(origVerts, pl.vertices),
          bbox,
          minGapMm: null,
          outOfBounds,
        });
      } else if ("center" in pl && Array.isArray(pl.center) && pl.center.length >= 2) {
        const radius = spec && "radius" in spec ? (spec as InputPieceCircle).radius : 1;
        const bbox = computeBbox(undefined, pl.center, radius);
        const outOfBounds =
          bbox.minX < -CONTEST_EPSILON ||
          bbox.minY < -CONTEST_EPSILON ||
          bbox.maxX > instance.L + CONTEST_EPSILON ||
          bbox.maxY > instance.W + CONTEST_EPSILON;
        pieces.push({
          index: pieces.length,
          setId: pl.set_id,
          pieceId: pl.piece_id,
          kind: "circle",
          center: pl.center,
          radius,
          areaMm2: Math.PI * radius * radius,
          rotationDeg: 0,
          bbox,
          minGapMm: null,
          outOfBounds,
        });
      }
    });
  } else {
    const sol = solutionRaw as InternalSolution;
    let index = 0;
    sol.sets.forEach((set, setIdx) => {
      if (!set || !Array.isArray(set.placements)) return;
      const setId = setIdx + 1;
      setIds.add(setId);
      for (const pl of set.placements) {
        recordSetPiece(setId, pl.piece_id);
        const spec = pieceMap.get(pl.piece_id);
        if (!spec) {
          unknownPieceCount++;
          continue;
        }
        if ("vertices" in spec && Array.isArray(spec.vertices) && spec.vertices.length >= 3) {
          const anchor = spec.vertices[0];
          const local = spec.vertices.map(([x, y]) => [x - anchor[0], y - anchor[1]] as Point2D);
          const placed = applyRigidTransform(local, pl.rotation_deg, pl.translation_mm);
          const bbox = computeBbox(placed);
          const outOfBounds =
            bbox.minX < -CONTEST_EPSILON ||
            bbox.minY < -CONTEST_EPSILON ||
            bbox.maxX > instance.L + CONTEST_EPSILON ||
            bbox.maxY > instance.W + CONTEST_EPSILON;
          pieces.push({
            index: index++,
            setId,
            pieceId: pl.piece_id,
            kind: "polygon",
            vertices: placed,
            areaMm2: polygonAreaMm2(placed),
            rotationDeg: pl.rotation_deg,
            bbox,
            minGapMm: null,
            outOfBounds,
          });
        } else {
          const radius = spec && "radius" in spec ? (spec as InputPieceCircle).radius : 1;
          const bbox = computeBbox(undefined, pl.translation_mm, radius);
          const outOfBounds =
            bbox.minX < -CONTEST_EPSILON ||
            bbox.minY < -CONTEST_EPSILON ||
            bbox.maxX > instance.L + CONTEST_EPSILON ||
            bbox.maxY > instance.W + CONTEST_EPSILON;
          pieces.push({
            index: index++,
            setId,
            pieceId: pl.piece_id,
            kind: "circle",
            center: pl.translation_mm,
            radius,
            areaMm2: Math.PI * radius * radius,
            rotationDeg: pl.rotation_deg,
            bbox,
            minGapMm: null,
            outOfBounds,
          });
        }
      }
    });
  }

  // Broad-phase 100 mm grid matching the Rust validator to find close/colliding pairs quickly.
  const grid = new Map<string, number[]>();
  const oversizedIndices: number[] = [];
  const pad = TIGHT_THRESHOLD + 0.5;
  for (const p of pieces) {
    const cx0 = Math.floor((p.bbox.minX - pad) / GRID_CELL_MM);
    const cx1 = Math.floor((p.bbox.maxX + pad) / GRID_CELL_MM);
    const cy0 = Math.floor((p.bbox.minY - pad) / GRID_CELL_MM);
    const cy1 = Math.floor((p.bbox.maxY + pad) / GRID_CELL_MM);
    if ((cx1 - cx0 + 1) * (cy1 - cy0 + 1) > 4096) {
      oversizedIndices.push(p.index);
      continue;
    }
    for (let cx = cx0; cx <= cx1; cx++) {
      for (let cy = cy0; cy <= cy1; cy++) {
        const key = `${cx},${cy}`;
        const bucket = grid.get(key) ?? [];
        bucket.push(p.index);
        grid.set(key, bucket);
      }
    }
  }

  const checkedPairs = new Set<string>();
  const warnings: GapWarning[] = [];
  let minGapMm: number | null = null;

  const inspectPair = (idx1: number, idx2: number) => {
    const aIdx = Math.min(idx1, idx2);
    const bIdx = Math.max(idx1, idx2);
    if (aIdx === bIdx) return;
    const pairKey = `${aIdx}:${bIdx}`;
    if (checkedPairs.has(pairKey)) return;
    checkedPairs.add(pairKey);

    const a = pieces[aIdx];
    const b = pieces[bIdx];
    if (bboxDistance(a.bbox, b.bbox) > TIGHT_THRESHOLD + 0.1) return;

    const { dist, pointA, pointB } = pieceDistance(a, b);
    if (a.minGapMm === null || dist < a.minGapMm) a.minGapMm = dist;
    if (b.minGapMm === null || dist < b.minGapMm) b.minGapMm = dist;
    if (minGapMm === null || dist < minGapMm) minGapMm = dist;

    if (dist < TIGHT_THRESHOLD) {
      warnings.push({
        pieceAIndex: a.index,
        pieceBIndex: b.index,
        pieceAId: a.pieceId,
        pieceBId: b.pieceId,
        setA: a.setId,
        setB: b.setId,
        distanceMm: dist,
        severity: dist < CONTEST_CLEARANCE - CONTEST_EPSILON ? "violation" : "tight",
        pointA,
        pointB,
      });
    }
  };

  for (const bucket of grid.values()) {
    for (let i = 0; i < bucket.length; i++) {
      for (let j = i + 1; j < bucket.length; j++) {
        inspectPair(bucket[i], bucket[j]);
      }
    }
  }

  for (const oversizedIdx of oversizedIndices) {
    for (let j = 0; j < pieces.length; j++) {
      inspectPair(oversizedIdx, j);
    }
  }

  const outOfBoundsCount = pieces.filter((p) => p.outOfBounds).length;
  const violationCount = warnings.filter((w) => w.severity === "violation").length;
  const tightCount = warnings.filter((w) => w.severity === "tight").length;

  let completeSets = 0;
  let incompleteSetCount = 0;
  for (const setId of setIds) {
    const counts = setPieceCounts.get(setId);
    const matchesRecipe =
      counts !== undefined &&
      counts.size === instance.pieces.length &&
      instance.pieces.every((spec) => counts.get(spec.id) === spec.quantity);
    if (matchesRecipe) completeSets++;
    else incompleteSetCount++;
  }

  let usedLengthMm = 0;
  for (const p of pieces) {
    if (p.bbox.maxX > usedLengthMm) usedLengthMm = p.bbox.maxX;
  }
  usedLengthMm = Math.min(instance.L, Math.max(0, usedLengthMm));

  const sheetArea = instance.L * instance.W;
  const occupiedArea = Math.min(sheetArea, completeSets * setAreaMm2);
  const wasteAreaMm2 = sheetArea - occupiedArea;
  const utilizationRatio = sheetArea > 0 ? occupiedArea / sheetArea : 0;
  const endRemnantAreaMm2 = Math.max(0, (instance.L - usedLengthMm) * instance.W);

  // Tight contacts in [1.0 - 1e-6, 1.05) mm are strictly valid under contest rules;
  // surface them in `tightCount`/`warnings` without downgrading `validationStatus`.
  const validationStatus: InspectedLayout["validationStatus"] =
    outOfBoundsCount > 0 || violationCount > 0 || unknownPieceCount > 0 || incompleteSetCount > 0
      ? "invalid"
      : "valid";

  return {
    id: meta.id,
    label: meta.label,
    format,
    sheetL: instance.L,
    sheetW: instance.W,
    completeSets,
    pieceCount: pieces.length,
    setAreaMm2,
    wasteAreaMm2,
    utilizationRatio,
    utilizationPct: utilizationRatio * 100,
    usedLengthMm,
    endRemnantAreaMm2,
    minGapMm,
    outOfBoundsCount,
    violationCount,
    tightCount,
    validationStatus,
    parityVerified: false,
    pieceCatalog,
    pieces,
    warnings,
  };
}
