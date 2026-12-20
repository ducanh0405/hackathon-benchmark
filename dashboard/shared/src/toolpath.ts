export interface ToolpathPoint {
  x: number;
  y: number;
  piece_index: number;
  piece_id?: string;
}

export interface ToolpathSegment {
  from: [number, number];
  to: [number, number];
}

export interface ToolpathRoute {
  cut_order: number[];
  start_point: ToolpathPoint | null;
  end_point: ToolpathPoint | null;
  origin_to_start_mm: number;
  inter_piece_rapid_mm: number;
  total_rapid_mm: number;
  reduction_pct: number;
  rapid_segments: ToolpathSegment[];
}

export interface ToolpathResult {
  home: [number, number];
  piece_count: number;
  original: ToolpathRoute;
  nearestNeighbor: ToolpathRoute;
  twoOpt: ToolpathRoute;
  outputPath?: string;
}

export interface ToolpathOptimizationRequest {
  inputJson: string;
  solutionJson: string;
  format: "official" | "internal";
  home?: [number, number];
  save?: boolean;
}

export interface ToolpathSource {
  inputJson: string;
  solutionJson: string;
}
