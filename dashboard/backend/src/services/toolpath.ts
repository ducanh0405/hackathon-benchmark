import fs from "node:fs/promises";
import path from "node:path";
import type { ToolpathPoint, ToolpathResult, ToolpathRoute, ToolpathSegment } from "@gltech/shared";

interface Piece {
  index: number;
  pieceId: string;
  centroid: [number, number];
  boundary: [number, number][];
}
type Obj = Record<string, unknown>;
type Pair = { from: [number, number]; to: [number, number]; distance: number };

const MAX_PLACEMENTS = 5_000;
const MAX_POLYGON_SAMPLES = 24;
const MAX_BOUNDARY_CHECKS = 100_000_000;

function object(value: unknown, label: string): Obj {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(`${label} must be a JSON object`);
  return value as Obj;
}

function parse(value: unknown, label: string): Obj {
  try { return object(typeof value === "string" ? JSON.parse(value) : value, label); }
  catch (error) { throw new Error(`Invalid ${label}: ${error instanceof Error ? error.message : String(error)}`); }
}

function point(value: unknown, label: string): [number, number] {
  if (!Array.isArray(value) || value.length < 2 || !Number.isFinite(value[0]) || !Number.isFinite(value[1])) {
    throw new Error(`${label} must contain finite x/y coordinates`);
  }
  return [value[0] as number, value[1] as number];
}

function distance(a: [number, number], b: [number, number]): number {
  const d = Math.hypot(a[0] - b[0], a[1] - b[1]);
  if (!Number.isFinite(d)) throw new Error("Placement coordinates produce a non-finite distance");
  return d;
}

function centroid(vertices: [number, number][]): [number, number] {
  let area2 = 0; let xSum = 0; let ySum = 0;
  for (let i = 0; i < vertices.length; i++) {
    const [x1, y1] = vertices[i]; const [x2, y2] = vertices[(i + 1) % vertices.length];
    const cross = x1 * y2 - x2 * y1;
    area2 += cross; xSum += (x1 + x2) * cross; ySum += (y1 + y2) * cross;
  }
  if (Math.abs(area2) < 1e-12) {
    return [vertices.reduce((s, p) => s + p[0], 0) / vertices.length,
      vertices.reduce((s, p) => s + p[1], 0) / vertices.length];
  }
  return [xSum / (3 * area2), ySum / (3 * area2)];
}

function polygonPoints(value: unknown, label: string): [number, number][] {
  if (!Array.isArray(value) || value.length < 3) throw new Error(`${label} must contain at least 3 vertices`);
  return value.map((p, i) => point(p, `${label}[${i}]`));
}

function samplePolygon(all: [number, number][]): [number, number][] {
  if (all.length <= MAX_POLYGON_SAMPLES) return all;
  return Array.from({ length: MAX_POLYGON_SAMPLES }, (_, i) => all[Math.floor(i * all.length / MAX_POLYGON_SAMPLES)]);
}

function makePiece(index: number, id: string, boundary: [number, number][], center?: [number, number]): Piece {
  if (!boundary.length) throw new Error(`Piece ${JSON.stringify(id)} has no boundary points`);
  const pieceCenter = center ?? centroid(boundary);
  if (!Number.isFinite(pieceCenter[0]) || !Number.isFinite(pieceCenter[1])) throw new Error(`Piece ${JSON.stringify(id)} has non-finite coordinates`);
  return { index, pieceId: id, centroid: pieceCenter, boundary };
}

function radius(id: string, catalog: Map<string, Obj>, placementRadius?: unknown): number {
  const value = placementRadius ?? catalog.get(id)?.radius;
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    throw new Error(`Circle piece_id ${JSON.stringify(id)} is missing a positive radius in inputJson`);
  }
  return value;
}

function circle(center: [number, number], r: number): [number, number][] {
  return Array.from({ length: 12 }, (_, i) => {
    const angle = 2 * Math.PI * i / 12;
    const candidate: [number, number] = [center[0] + r * Math.cos(angle), center[1] + r * Math.sin(angle)];
    if (!candidate.every(Number.isFinite)) throw new Error("Circle boundary produces non-finite coordinates");
    return candidate;
  });
}

function parsePieces(input: Obj, solution: Obj, format: "official" | "internal"): { pieces: Piece[]; L: number; W: number } {
  if (!Array.isArray(input.pieces)) throw new Error("inputJson must contain a pieces array");
  const catalog = new Map<string, Obj>();
  input.pieces.forEach((v, i) => {
    const item = object(v, `inputJson.pieces[${i}]`);
    if (typeof item.id !== "string") throw new Error(`inputJson.pieces[${i}].id must be a string`);
    catalog.set(item.id, item);
  });
  const pieces: Piece[] = [];
  const add = (placement: Obj, label: string, setIndex: number) => {
    const id = placement.piece_id;
    if (typeof id !== "string" || !catalog.has(id)) throw new Error(`${label}: piece_id ${JSON.stringify(id)} is missing from inputJson`);
    if (Array.isArray(placement.vertices)) {
      const vertices = polygonPoints(placement.vertices, `${label}.vertices`);
      pieces.push(makePiece(pieces.length, id, samplePolygon(vertices), centroid(vertices)));
      return;
    }
    const center = point(placement.center ?? placement.translation_mm, `${label} center`);
    const spec = catalog.get(id)!;
    if (Array.isArray(spec.vertices) && format === "internal") {
      const source = polygonPoints(spec.vertices, `inputJson piece ${id}.vertices`);
      const rotation = placement.rotation_deg;
      if (typeof rotation !== "number" || !Number.isFinite(rotation)) throw new Error(`${label}.rotation_deg must be finite`);
      const angle = rotation * Math.PI / 180; const cos = Math.cos(angle); const sin = Math.sin(angle);
      const anchor = source[0];
      const boundary = source.map(([x, y]) => {
        const dx = x - anchor[0]; const dy = y - anchor[1];
        const transformed: [number, number] = [dx * cos - dy * sin + center[0], dx * sin + dy * cos + center[1]];
        if (!transformed.every(Number.isFinite)) throw new Error(`Transformed boundary for ${id} has non-finite coordinates`);
        return transformed;
      });
      pieces.push(makePiece(pieces.length, id, samplePolygon(boundary), centroid(boundary)));
      return;
    }
    pieces.push(makePiece(pieces.length, id, circle(center, radius(id, catalog, placement.radius)), center));
    void setIndex;
  };
  if (format === "official") {
    if (!Array.isArray(solution.placements)) throw new Error("official solutionJson must contain placements[]");
    if (solution.placements.length > MAX_PLACEMENTS) throw new Error(`Toolpath supports at most ${MAX_PLACEMENTS} placements`);
    solution.placements.forEach((raw, i) => add(object(raw, `placements[${i}]`), `placements[${i}]`, i));
  } else {
    if (!Array.isArray(solution.sets)) throw new Error("internal solutionJson must contain sets[]");
    solution.sets.forEach((rawSet, i) => {
      const set = object(rawSet, `sets[${i}]`);
      if (!Array.isArray(set.placements)) throw new Error(`sets[${i}] must contain placements[]`);
      set.placements.forEach((raw, j) => {
        if (pieces.length >= MAX_PLACEMENTS) throw new Error(`Toolpath supports at most ${MAX_PLACEMENTS} placements`);
        add(object(raw, `sets[${i}].placements[${j}]`), `sets[${i}].placements[${j}]`, i);
      });
    });
  }
  return { pieces, L: Number.isFinite(input.L) ? Number(input.L) : 0, W: Number.isFinite(input.W) ? Number(input.W) : 0 };
}

function nearestBoundary(origin: [number, number], piece: Piece): { point: [number, number]; distance: number } {
  let nearest = piece.boundary[0]; let best = distance(origin, nearest);
  for (const candidate of piece.boundary.slice(1)) {
    const d = distance(origin, candidate);
    if (d < best) { nearest = candidate; best = d; }
  }
  return { point: nearest, distance: best };
}

function choosePiercePoints(order: number[], pieces: Piece[], home: [number, number]): [number, number][] {
  if (!order.length) return [];
  const pierce = order.map((index) => [...pieces[index].boundary[0]] as [number, number]);
  for (let pass = 0; pass < 2; pass++) {
    for (let position = 0; position < order.length; position++) {
      const previous = position === 0 ? home : pierce[position - 1];
      const following = position + 1 < order.length ? pierce[position + 1] : null;
      let best = pieces[order[position]].boundary[0];
      let bestCost = Number.POSITIVE_INFINITY;
      for (const candidate of pieces[order[position]].boundary) {
        const cost = distance(previous, candidate) + (following ? distance(candidate, following) : 0);
        if (cost < bestCost) { best = candidate; bestCost = cost; }
      }
      pierce[position] = best;
    }
  }
  return pierce;
}

function segmentLength(segments: ToolpathSegment[]): number {
  return segments.reduce((sum, segment) => sum + distance(segment.from, segment.to), 0);
}

function assertRouteSane(order: number[], segments: ToolpathSegment[], pieceCount: number): void {
  if (order.length !== pieceCount || new Set(order).size !== pieceCount
    || order.some((piece) => piece < 0 || piece >= pieceCount)) {
    throw new Error("Optimized cut order must contain every piece exactly once");
  }
  if (segments.length !== Math.max(0, pieceCount - 1)) {
    throw new Error("Rapid segment count must be piece_count - 1");
  }
  for (let i = 0; i + 1 < segments.length; i++) {
    if (segments[i].to[0] !== segments[i + 1].from[0]
      || segments[i].to[1] !== segments[i + 1].from[1]) {
      throw new Error("Rapid segments must form one continuous polyline");
    }
  }
}

function startCandidates(pieces: Piece[], home: [number, number]): number[] {
  if (pieces.length <= 200) return pieces.map((p) => p.index);
  return pieces.map((p) => p.index)
    .sort((a, b) => nearestBoundary(home, pieces[a]).distance - nearestBoundary(home, pieces[b]).distance)
    .slice(0, 16);
}

function nearestNeighbor(pieces: Piece[], start: number): number[] {
  if (!pieces.length) return [];
  const remaining = new Uint8Array(pieces.length).fill(1);
  remaining[start] = 0;
  const route = [start]; let current = start;
  for (let n = 1; n < pieces.length; n++) {
    let best = -1; let bestDistance = Number.POSITIVE_INFINITY;
    for (let candidate = 0; candidate < pieces.length; candidate++) {
      if (!remaining[candidate]) continue;
      const d = distance(pieces[current].centroid, pieces[candidate].centroid);
      if (d < bestDistance) { best = candidate; bestDistance = d; }
    }
    route.push(best); remaining[best] = 0; current = best;
  }
  return route;
}

function nearestPieceNeighbors(pieces: Piece[], limit: number): number[][] {
  return pieces.map((piece, index) => {
    const heapIndices: number[] = [];
    const heapDistances: number[] = [];
    for (const candidate of pieces) {
      if (candidate.index === index) continue;
      const candidateDistance = distance(piece.centroid, candidate.centroid);
      if (heapIndices.length < limit) {
        let position = heapIndices.length;
        heapIndices.push(candidate.index);
        heapDistances.push(candidateDistance);
        while (position > 0) {
          const parent = Math.floor((position - 1) / 2);
          if (heapDistances[parent] >= candidateDistance) break;
          heapIndices[position] = heapIndices[parent];
          heapDistances[position] = heapDistances[parent];
          position = parent;
        }
        heapIndices[position] = candidate.index;
        heapDistances[position] = candidateDistance;
      } else if (candidateDistance < heapDistances[0]) {
        let position = 0;
        while (true) {
          const left = position * 2 + 1;
          const right = left + 1;
          if (left >= limit) break;
          const farther = right < limit && heapDistances[right] > heapDistances[left] ? right : left;
          if (heapDistances[farther] <= candidateDistance) break;
          heapIndices[position] = heapIndices[farther];
          heapDistances[position] = heapDistances[farther];
          position = farther;
        }
        heapIndices[position] = candidate.index;
        heapDistances[position] = candidateDistance;
      }
    }
    return heapIndices.map((neighbor, position) => ({ neighbor, distance: heapDistances[position] }))
      .sort((a, b) => a.distance - b.distance)
      .map((entry) => entry.neighbor);
  });
}

function twoOpt(
  route: number[], edgeDistance: (a: number, b: number) => number,
  homeDistances: number[], neighbors: number[][] | null,
): number[] {
  const out = [...route]; const exact = out.length <= 200;
  if (out.length < 2) return out;
  const homeStarts = Array.from({ length: out.length }, (_, piece) => piece)
    .sort((a, b) => homeDistances[a] - homeDistances[b]).slice(0, 16);
  const maxIterations = exact ? Number.POSITIVE_INFINITY : 40;
  for (let iteration = 0; iteration < maxIterations; iteration++) {
    let bestGain = 1e-9; let bestPair: [number, number] | null = null;
    const positions = new Int32Array(out.length);
    out.forEach((piece, position) => { positions[piece] = position; });
    for (let left = -1; left < out.length - 1; left++) {
      let rights: number[];
      if (exact) {
        rights = Array.from({ length: Math.max(0, out.length - left - 2) }, (_, i) => left + 2 + i);
      } else {
        const anchor = left < 0 ? out[0] : out[left];
        const candidateRights = new Set((neighbors?.[anchor] ?? []).map((piece) => positions[piece]));
        if (left < 0) {
          for (const piece of homeStarts) candidateRights.add(positions[piece]);
        } else {
          for (const piece of neighbors?.[out[left + 1]] ?? []) candidateRights.add(positions[piece] - 1);
        }
        rights = [...candidateRights].filter((position) => position >= left + 2 && position < out.length)
          .sort((a, b) => a - b);
      }
      for (const right of rights) {
        let oldDistance: number; let newDistance: number;
        if (left < 0) {
          oldDistance = homeDistances[out[0]];
          newDistance = homeDistances[out[right]];
        } else {
          oldDistance = edgeDistance(out[left], out[left + 1]);
          newDistance = edgeDistance(out[left], out[right]);
        }
        if (right + 1 < out.length) {
          oldDistance += edgeDistance(out[right], out[right + 1]);
          newDistance += edgeDistance(out[left + 1], out[right + 1]);
        }
        if (oldDistance - newDistance > bestGain) {
          bestGain = oldDistance - newDistance; bestPair = [left, right];
        }
      }
    }
    if (!bestPair) break;
    const [left, right] = bestPair;
    const reversed = out.slice(left + 1, right + 1).reverse();
    out.splice(left + 1, reversed.length, ...reversed);
  }
  return out;
}

function pairFor(aIndex: number, bIndex: number, pieces: Piece[], cache: Map<string, Pair>, work: { checks: number }): Pair {
  const low = Math.min(aIndex, bIndex); const high = Math.max(aIndex, bIndex);
  const key = `${low}:${high}`;
  let pair = cache.get(key);
  if (!pair) {
    const a = pieces[low].boundary; const b = pieces[high].boundary;
    work.checks += a.length * b.length;
    if (work.checks > MAX_BOUNDARY_CHECKS) throw new Error(`Toolpath boundary search exceeds ${MAX_BOUNDARY_CHECKS.toLocaleString()} pair checks`);
    let from = a[0]; let to = b[0]; let best = Number.POSITIVE_INFINITY;
    for (const pointA of a) for (const pointB of b) {
      const d = distance(pointA, pointB);
      if (d < best) { from = pointA; to = pointB; best = d; }
    }
    pair = { from, to, distance: best }; cache.set(key, pair);
  }
  return aIndex <= bIndex ? pair : { from: pair.to, to: pair.from, distance: pair.distance };
}

function makeRoute(
  order: number[], pieces: Piece[], home: [number, number], originalTotal: number,
): ToolpathRoute {
  if (!order.length) {
    return { cut_order: [], start_point: null, end_point: null, origin_to_start_mm: 0,
      inter_piece_rapid_mm: 0, total_rapid_mm: 0, reduction_pct: 0, rapid_segments: [] };
  }
  const pierce = choosePiercePoints(order, pieces, home);
  const rapidSegments = pierce.slice(0, -1).map((from, i) => ({ from, to: pierce[i + 1] }));
  const interPiece = segmentLength(rapidSegments);
  const originDistance = distance(home, pierce[0]);
  const total = originDistance + interPiece;
  const startPoint: ToolpathPoint = { x: pierce[0][0], y: pierce[0][1], piece_index: order[0], piece_id: pieces[order[0]].pieceId };
  const lastPierce = pierce[pierce.length - 1];
  const endPoint: ToolpathPoint = { x: lastPierce[0], y: lastPierce[1], piece_index: order[order.length - 1], piece_id: pieces[order[order.length - 1]].pieceId };
  assertRouteSane(order, rapidSegments, pieces.length);
  return {
    cut_order: order, start_point: startPoint, end_point: endPoint,
    origin_to_start_mm: originDistance, inter_piece_rapid_mm: interPiece, total_rapid_mm: total,
    reduction_pct: originalTotal > 0 ? Number(((originalTotal - total) / originalTotal * 100).toFixed(2)) : 0,
    rapid_segments: rapidSegments,
  };
}

export function optimizeToolpath(
  inputValue: unknown, solutionValue: unknown, format: "official" | "internal",
  home: [number, number] = [0, 0],
): ToolpathResult {
  const input = parse(inputValue, "inputJson"); const solution = parse(solutionValue, "solutionJson");
  const { pieces } = parsePieces(input, solution, format);
  const cache = new Map<string, Pair>(); const work = { checks: 0 };
  const originalOrder = pieces.map((p) => p.index);
  const original = makeRoute(originalOrder, pieces, home, 0);
  const starts = startCandidates(pieces, home);
  let bestNN: ToolpathRoute | null = null; let bestTwoOpt: ToolpathRoute | null = null;
  const edgeDistance = (a: number, b: number) => pairFor(a, b, pieces, cache, work).distance;
  const homeDistances = pieces.map((piece) => nearestBoundary(home, piece).distance);
  const neighbors = pieces.length <= 200 ? null : nearestPieceNeighbors(pieces, 16);
  const initialRoutes = starts.map((start) => {
    const order = nearestNeighbor(pieces, start);
    const roughTotal = homeDistances[order[0]] + order.slice(0, -1)
      .reduce((sum, piece, i) => sum + edgeDistance(piece, order[i + 1]), 0);
    const route = makeRoute(order, pieces, home, original.total_rapid_mm);
    if (!bestNN || route.total_rapid_mm < bestNN.total_rapid_mm) bestNN = route;
    return { order, roughTotal };
  }).sort((a, b) => a.roughTotal - b.roughTotal).slice(0, 8);
  for (const { order } of initialRoutes) {
    const improvedOrder = twoOpt(order, edgeDistance, homeDistances, neighbors);
    for (const candidateOrder of [improvedOrder, [...improvedOrder].reverse()]) {
      const improved = makeRoute(candidateOrder, pieces, home, original.total_rapid_mm);
      if (!bestTwoOpt || improved.total_rapid_mm < bestTwoOpt.total_rapid_mm) bestTwoOpt = improved;
    }
  }
  return {
    home, piece_count: pieces.length, original,
    nearestNeighbor: bestNN ?? makeRoute([], pieces, home, original.total_rapid_mm),
    twoOpt: bestTwoOpt ?? makeRoute([], pieces, home, original.total_rapid_mm),
  };
}

export async function saveToolpathResult(
  result: ToolpathResult, outputDir: string, layoutName: string,
): Promise<ToolpathResult> {
  await fs.mkdir(outputDir, { recursive: true });
  const base = path.basename(layoutName, path.extname(layoutName))
    .replace(/[^a-zA-Z0-9_-]+/g, "-").replace(/^-|-$/g, "").slice(0, 80) || "toolpath";
  let outputPath = "";
  const saved = { ...result };
  for (let suffix = 1; ; suffix++) {
    const suffixText = suffix === 1 ? "" : `-${suffix}`;
    outputPath = path.join(outputDir, `${base}${suffixText}.toolpath.json`);
    saved.outputPath = outputPath;
    try {
      await fs.writeFile(outputPath, `${JSON.stringify(saved, null, 2)}\n`, { encoding: "utf8", flag: "wx" });
      break;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
    }
  }
  return saved;
}

export async function runOptionalToolpath(
  enabled: boolean | undefined,
  run: () => Promise<{ outputPath: string; layoutId: string } | null>,
): Promise<{ outputPath: string; layoutId: string } | null> {
  if (enabled !== true) return null;
  return run();
}
