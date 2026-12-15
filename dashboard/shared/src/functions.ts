export type HttpMethod = "GET" | "POST";

export type FunctionGroup =
  | "sources"
  | "layouts"
  | "benchmark"
  | "checker"
  | "system";

export interface CapabilityDescriptor {
  id: string;
  group: FunctionGroup;
  method: HttpMethod;
  path: string;
  summary: string;
  streaming: boolean;
}
