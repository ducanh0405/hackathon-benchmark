import type { Express, Request, Response } from "express";
import { benchmarkFunctions } from "./benchmark.fn.js";
import { checkerFunctions } from "./checker.fn.js";
import { layoutFunctions } from "./layouts.fn.js";
import { sourceFunctions } from "./sources.fn.js";
import { systemFunctions } from "./system.fn.js";
import { toolpathFunctions } from "./toolpath.fn.js";
import {
  HttpError,
  toCapabilityDescriptor,
  type FunctionContext,
  type ServerFunctionSpec,
} from "./types.js";

export const FUNCTION_REGISTRY: ServerFunctionSpec[] = [
  ...sourceFunctions,
  ...layoutFunctions,
  ...benchmarkFunctions,
  ...checkerFunctions,
  ...toolpathFunctions,
  ...systemFunctions,
];

export function mountFunctionRegistry(app: Express, ctx: FunctionContext): void {
  app.get("/api/capabilities", (_req, res) => {
    res.json({
      capabilities: [
        ...FUNCTION_REGISTRY.map(toCapabilityDescriptor),
        {
          id: "system.capabilities",
          group: "system",
          method: "GET",
          path: "/api/capabilities",
          summary: "Describe all auto-dispatched backend functions registered in FUNCTION_REGISTRY.",
          streaming: false,
        },
      ],
    });
  });

  for (const spec of FUNCTION_REGISTRY) {
    const handler = async (req: Request, res: Response) => {
      if (spec.rawHandler) {
        await spec.rawHandler(req, res, ctx);
        return;
      }
      if (!spec.execute) {
        res.status(500).json({ error: `Function ${spec.id} has no execute handler` });
        return;
      }
      try {
        const result = await spec.execute(req, ctx);
        res.json(result);
      } catch (err) {
        if (err instanceof HttpError) {
          res.status(err.statusCode).json({ error: err.message });
          return;
        }
        res.status(500).json({ error: err instanceof Error ? err.message : String(err) });
      }
    };

    if (spec.method === "GET") {
      app.get(spec.path, handler);
    } else {
      app.post(spec.path, handler);
    }
  }
}
