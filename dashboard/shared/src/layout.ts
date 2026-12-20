export type Point2D = [number, number];

export interface InputPiecePolygon {
  id: string;
  quantity: number;
  vertices: Point2D[];
}

export interface InputPieceCircle {
  id: string;
  quantity: number;
  radius: number;
}

export type InputPieceType = InputPiecePolygon | InputPieceCircle;

export interface DefectRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface InputInstance {
  L: number;
  W: number;
  pieces: InputPieceType[];
  allowed_angles?: number[];
  defects?: DefectRect[];
}

export interface OfficialPlacementPolygon {
  set_id: number;
  piece_id: string;
  vertices: Point2D[];
}

export interface OfficialPlacementCircle {
  set_id: number;
  piece_id: string;
  center: Point2D;
}

export type OfficialPlacement = OfficialPlacementPolygon | OfficialPlacementCircle;

export interface OfficialSolution {
  placements: OfficialPlacement[];
}

export interface InternalPlacement {
  piece_id: string;
  rotation_deg: number;
  translation_mm: Point2D;
}

export interface InternalPlacedSet {
  placements: InternalPlacement[];
}

export interface InternalSolution {
  sets: InternalPlacedSet[];
}

export interface NormalizedPiece {
  index: number;
  setId: number;
  pieceId: string;
  kind: "polygon" | "circle";
  vertices?: Point2D[];
  center?: Point2D;
  radius?: number;
  areaMm2: number;
  rotationDeg: number;
  bbox: { minX: number; minY: number; maxX: number; maxY: number };
  minGapMm: number | null;
  outOfBounds: boolean;
}

export interface GapWarning {
  pieceAIndex: number;
  pieceBIndex: number;
  pieceAId: string;
  pieceBId: string;
  setA: number;
  setB: number;
  distanceMm: number;
  severity: "violation" | "tight";
  pointA: Point2D;
  pointB: Point2D;
}

export interface PieceCatalogItem {
  id: string;
  quantity: number;
  kind: "polygon" | "circle";
  vertices?: Point2D[];
  radius?: number;
  widthMm: number;
  heightMm: number;
  areaMm2: number;
}

export interface InspectedLayout {
  id?: string;
  label?: string;
  format: "official" | "internal";
  sheetL: number;
  sheetW: number;
  completeSets: number;
  pieceCount: number;
  setAreaMm2: number;
  wasteAreaMm2: number;
  utilizationRatio: number;
  utilizationPct: number;
  usedLengthMm: number;
  endRemnantAreaMm2: number;
  minGapMm: number | null;
  outOfBoundsCount: number;
  violationCount: number;
  tightCount: number;
  validationStatus: "valid" | "warning" | "invalid";
  parityVerified: false;
  pieceCatalog: PieceCatalogItem[];
  pieces: NormalizedPiece[];
  warnings: GapWarning[];
  toolpathSource?: import("./toolpath.js").ToolpathSource;
}
