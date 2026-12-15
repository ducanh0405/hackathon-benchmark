import fs from "node:fs";
import path from "node:path";
import yaml from "js-yaml";
import { describe, expect, it } from "vitest";
import { buildPaths } from "../config/paths.js";

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  const num = Number.parseInt(clean, 16);
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function relativeLuminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrastRatio(hexA: string, hexB: string): number {
  const la = relativeLuminance(hexA);
  const lb = relativeLuminance(hexB);
  const lighter = Math.max(la, lb);
  const darker = Math.min(la, lb);
  return (lighter + 0.05) / (darker + 0.05);
}

describe("DESIGN.md tokens & WCAG AA contrast", () => {
  it("validates DESIGN.md front matter colors achieve >= 4.5:1 contrast", () => {
    const { designMdPath } = buildPaths();
    expect(fs.existsSync(designMdPath)).toBe(true);
    const raw = fs.readFileSync(designMdPath, "utf8");
    const match = raw.match(/^---\r?\n([\s\S]*?)\r?\n---/);
    expect(match).not.toBeNull();
    const frontMatter = yaml.load(match![1]) as { colors: Record<string, string> };
    const c = frontMatter.colors;

    // Light theme foreground pairs
    expect(contrastRatio(c.foreground, c.background)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c.foreground, c.surface)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["on-primary"], c.primary)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["on-accent"], c.accent)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c.success, c.surface)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c.danger, c.surface)).toBeGreaterThanOrEqual(4.5);

    // Dark theme foreground pairs
    expect(contrastRatio(c["dark-foreground"], c["dark-background"])).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["dark-foreground"], c["dark-surface"])).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["dark-muted"], c["dark-surface"])).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["dark-on-primary"], c["dark-primary"])).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(c["dark-primary"], c["dark-surface"])).toBeGreaterThanOrEqual(4.5);

    // Ensure designMdPath lives inside dashboard/
    expect(path.basename(designMdPath)).toBe("DESIGN.md");
  });
});
