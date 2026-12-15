import type { CapabilityDescriptor, FunctionGroup, HttpMethod } from "@gltech/shared";
import type { Request, Response } from "express";
import type { AppPaths } from "../config/paths.js";
import type { CsvStore } from "../services/csvStore.js";
import type { JobLockService } from "../services/jobLock.js";

export interface FunctionContext {
  paths: AppPaths;
  csvStore: CsvStore;
  jobLock: JobLockService;
}

export class HttpError extends Error {
  constructor(
    public readonly statusCode: number,
    message: string,
  ) {
    super(message);
  }
}

export interface ServerFunctionSpec<TResult = unknown> {
  id: string;
  group: FunctionGroup;
  method: HttpMethod;
  path: string;
  summary: string;
  streaming?: boolean;
  /** Optional raw Express handler for SSE streams or multipart uploads. */
  rawHandler?: (req: Request, res: Response, ctx: FunctionContext) => Promise<void> | void;
  execute?: (req: Request, ctx: FunctionContext) => Promise<TResult> | TResult;
}

export function toCapabilityDescriptor(spec: ServerFunctionSpec): CapabilityDescriptor {
  return {
    id: spec.id,
    group: spec.group,
    method: spec.method,
    path: spec.path,
    summary: spec.summary,
    streaming: Boolean(spec.streaming),
  };
}
