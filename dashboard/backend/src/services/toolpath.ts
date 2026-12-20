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

function radius(id: string, catalog: Map<string, Obj>): number {
  const value = catalog.get(id)?.radius;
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
    pieces.push(makePiece(pieces.length, id, circle(center, radius(id, catalog)), center));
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

function startCandidates(pieces: Piece[], home: [number, number], L: number, W: number): number[] {
  if (pieces.length <= 200) return pieces.map((p) => p.index);
  const selected = new Set(pieces.map((p) => p.index)
    .sort((a, b) => nearestBoundary(home, pieces[a]).distance - nearestBoundary(home, pieces[b]).distance)
    .slice(0, 16));
  for (const corner of [home, [home[0] + L, home[1]], [home[0], home[1] + W], [home[0] + L, home[1] + W]] as [number, number][]) {
    selected.add(pieces.reduce((best, p) => nearestBoundary(corner, p).distance < nearestBoundary(corner, pieces[best]).distance ? p.index : best, 0));
  }
  return [...selected].sort((a, b) => a - b);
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

function twoOpt(route: number[], pieces: Piece[]): number[] {
  const out = [...route]; const count = out.length;
  if (count < 4) return out;
  const iterations = count > 1_000 ? 2 : count > 50 ? 4 : 10;
  const maxChecks = count > 1_000 ? 20_000 : 250_000;
  const stride = Math.max(1, Math.ceil((count - 2) / 1_000));
  const lefts = Array.from({ length: Math.ceil((count - 2) / stride) }, (_, i) => i * stride);
  const checksPerLeft = Math.max(1, Math.floor(maxChecks / lefts.length));
  for (let iteration = 0; iteration < iterations; iteration++) {
    let bestGain = 0; let bestPair: [number, number] | null = null;
    for (const left of lefts) {
      const oldFirst = distance(pieces[out[left]].centroid, pieces[out[left + 1]].centroid);
      const rem = count - left - 2; const rightStride = Math.max(1, Math.ceil(rem / checksPerLeft));
      for (let right = left + 2; right < count; right += rightStride) {
        let oldD = oldFirst; let newD = distance(pieces[out[left]].centroid, pieces[out[right]].centroid);
        if (right + 1 < count) {
          oldD += distance(pieces[out[right]].centroid, pieces[out[right + 1]].centroid);
          newD += distance(pieces[out[left + 1]].centroid, pieces[out[right + 1]].centroid);
        }
        if (oldD - newD > bestGain) { bestGain = oldD - newD; bestPair = [left, right]; }
      }
    }
    if (!bestPair) break;
    const [left, right] = bestPair; out.splice(left + 1, right - left, ...out.slice(left + 1, right + 1).reverse());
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
  cache: Map<string, Pair>, work: { checks: number },
): ToolpathRoute {
  if (!order.length) {
    return { cut_order: [], start_point: null, end_point: null, origin_to_start_mm: 0,
      inter_piece_rapid_mm: 0, total_rapid_mm: 0, reduction_pct: 0, rapid_segments: [] };
  }
  const first = nearestBoundary(home, pieces[order[0]]);
  const rapidSegments: ToolpathSegment[] = [{ from: home, to: first.point }];
  let interPiece = 0; let end = first.point;
  for (let i = 0; i + 1 < order.length; i++) {
    const pair = pairFor(order[i], order[i + 1], pieces, cache, work);
    rapidSegments.push({ from: pair.from, to: pair.to });
    interPiece += pair.distance; end = pair.to;
  }
  const total = first.distance + interPiece;
  const startPoint: ToolpathPoint = { x: first.point[0], y: first.point[1], piece_index: order[0], piece_id: pieces[order[0]].pieceId };
  const endPoint: ToolpathPoint = { x: end[0], y: end[1], piece_index: order[order.length - 1], piece_id: pieces[order[order.length - 1]].pieceId };
  return {
    cut_order: order, start_point: startPoint, end_point: endPoint,
    origin_to_start_mm: first.distance, inter_piece_rapid_mm: interPiece, total_rapid_mm: total,
    reduction_pct: originalTotal > 0 ? Number(((originalTotal - total) / originalTotal * 100).toFixed(2)) : 0,
    rapid_segments: rapidSegments,
  };
}

export function optimizeToolpath(
  inputValue: unknown, solutionValue: unknown, format: "official" | "internal",
  home: [number, number] = [0, 0],
): ToolpathResult {
  const input = parse(inputValue, "inputJson"); const solution = parse(solutionValue, "solutionJson");
  const { pieces, L, W } = parsePieces(input, solution, format);
  const cache = new Map<string, Pair>(); const work = { checks: 0 };
  const originalOrder = pieces.map((p) => p.index);
  const original = makeRoute(originalOrder, pieces, home, 0, cache, work);
  const starts = startCandidates(pieces, home, L, W);
  let bestNN: ToolpathRoute | null = null; let bestTwoOpt: ToolpathRoute | null = null;
  for (const start of starts) {
    const nnOrder = nearestNeighbor(pieces, start);
    const nn = makeRoute(nnOrder, pieces, home, original.total_rapid_mm, cache, work);
    if (!bestNN || nn.total_rapid_mm < bestNN.total_rapid_mm) bestNN = nn;
    const improved = makeRoute(twoOpt(nnOrder, pieces), pieces, home, original.total_rapid_mm, cache, work);
    if (!bestTwoOpt || improved.total_rapid_mm < bestTwoOpt.total_rapid_mm) bestTwoOpt = improved;
  }
  return {
    home, piece_count: pieces.length, original,
    nearestNeighbor: bestNN ?? makeRoute([], pieces, home, original.total_rapid_mm, cache, work),
    twoOpt: bestTwoOpt ?? makeRoute([], pieces, home, original.total_rapid_mm, cache, work),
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
