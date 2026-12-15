import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const SHOTS_DIR =
  "C:\\Users\\PC\\.gemini\\antigravity\\brain\\d9043765-e3d6-44c0-9250-a98a2c846355\\scratch\\e2e-minimal";
const RESULTS_DIR = path.resolve(process.cwd(), "..", "results");
const UPLOADS_DIR = path.resolve(process.cwd(), "..", "data", "uploads");

function attachErrorListeners(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const failedRequests: string[] = [];

  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("pageerror", (err) => {
    pageErrors.push(String(err));
  });
  page.on("response", (res) => {
    if (res.status() >= 400 && res.url().includes("/api/")) {
      failedRequests.push(`${res.status()} ${res.url()}`);
    }
  });

  return { consoleErrors, pageErrors, failedRequests };
}

test.describe("GL-Tech Nesting Bench — Minimalist 3-Tab E2E", () => {
  test.beforeAll(() => {
    fs.mkdirSync(SHOTS_DIR, { recursive: true });
  });

  test.afterAll(async () => {
    if (fs.existsSync(RESULTS_DIR)) {
      for (const entry of fs.readdirSync(RESULTS_DIR)) {
        if (entry.startsWith("contest_input-") || entry.startsWith("batch-2sets-")) {
          fs.rmSync(path.join(RESULTS_DIR, entry), { recursive: true, force: true });
        }
      }
    }
    if (fs.existsSync(UPLOADS_DIR)) {
      for (const entry of fs.readdirSync(UPLOADS_DIR)) {
        if (entry.endsWith("-contest_input.json") || entry.endsWith("-set_000000.json")) {
          fs.rmSync(path.join(UPLOADS_DIR, entry), { force: true });
        }
      }
    }
    try {
      await fetch("http://127.0.0.1:3001/api/refresh", { method: "POST" });
    } catch {
      // Ignore if backend is stopped during teardown.
    }
  });

  test("1. Three minimalist tabs, Be Vietnam Pro, smoke_train3 default, all 7 bar labels, VI/EN & Dark", async ({
    page,
  }) => {
    const errs = attachErrorListeners(page);
    await page.goto("/?lang=vi&theme=light");

    const navButtons = page.getByRole("navigation", { name: "Primary tabs" }).getByRole("button");
    await expect(navButtons).toHaveCount(3);
    await expect(navButtons.nth(0)).toHaveText("Kết quả");
    await expect(navButtons.nth(1)).toHaveText("Soi 2D");
    await expect(navButtons.nth(2)).toHaveText("Chạy file mới");

    await expect(page.getByRole("heading", { name: "Bảng xếp hạng solver" })).toBeVisible();
    await expect(page.locator("tbody tr", { hasText: "sparrow" }).first()).toBeVisible();

    const bodyFont = await page.evaluate(() => getComputedStyle(document.body).fontFamily);
    expect(bodyFont).toContain("Be Vietnam Pro");

    await expect(page.getByText("21 hợp lệ")).toBeVisible();

    for (const solver of [
      "sparrow",
      "blf_multistart",
      "blf",
      "greedy",
      "maxrects_bssf",
      "shelf",
      "blf_nfp",
    ]) {
      await expect(
        page.getByTestId("waste-bar-chart").locator("tspan", { hasText: new RegExp(`^${solver}$`) }),
      ).toBeVisible();
    }

    await page.screenshot({ path: path.join(SHOTS_DIR, "01-results-light.png"), fullPage: false });

    await page.getByRole("button", { name: "EN", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Solver ranking" })).toBeVisible();
    await page.getByRole("button", { name: "Dark mode" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await page.screenshot({ path: path.join(SHOTS_DIR, "02-results-en-dark.png"), fullPage: false });

    await page.getByRole("button", { name: "Light mode" }).click();
    await page.getByRole("button", { name: "VI", exact: true }).click();

    expect(errs.consoleErrors).toEqual([]);
    expect(errs.pageErrors).toEqual([]);
    expect(errs.failedRequests).toEqual([]);
  });

  test("2. Run New File: import .json from computer, run shelf 3s, save to results/, and open 2D Inspector", async ({
    page,
  }) => {
    const errs = attachErrorListeners(page);
    await page.goto("/?lang=vi&theme=light");

    await page.getByRole("button", { name: "Chạy file mới", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Chạy bài toán mới từ máy" })).toBeVisible();

    const sampleInput = path.resolve(process.cwd(), "..", "examples", "contest_input.json");
    const sampleTrain = path.resolve(process.cwd(), "..", "data", "train", "set_000000.json");
    await page.locator('input[type="file"][multiple]').setInputFiles([sampleInput, sampleTrain]);

    const summary = page.getByTestId("selected-input-summary");
    await expect(summary).toContainText("contest_input.json");
    await expect(summary).toContainText("set_000000.json");

    // Clear and select 2 fast solvers (`maxrects_bssf`, `shelf`) -> 4 runs (Set 1 both solvers -> Set 2 both solvers).
    await page.getByRole("button", { name: "Bỏ chọn", exact: true }).click();
    await page.getByRole("button", { name: "maxrects_bssf", exact: true }).click();
    await page.getByRole("button", { name: "shelf", exact: true }).click();
    await page.getByRole("button", { name: "3s", exact: true }).click();
    await expect(summary).toContainText("Đã chọn 2 bài toán · chạy 2 solver/bài -> 4 lượt");
    await page.screenshot({ path: path.join(SHOTS_DIR, "03-run-new-file.png"), fullPage: false });

    await page.getByRole("button", { name: "Chạy & Lưu kết quả" }).click();

    const completedCard = page.getByTestId("runner-completed-card");
    await expect(completedCard).toBeVisible({ timeout: 25_000 });
    const logBox = page.getByTestId("runner-log-box");
    await expect(logBox).toBeVisible();
    await expect(logBox).toContainText("[1/4] contest_input.json (maxrects_bssf) ...");
    await expect(logBox).toContainText("mm2 waste |");
    await expect(logBox).toContainText("% used |");
    await expect(logBox).toContainText("[2/4] contest_input.json (shelf) ...");
    await expect(logBox).toContainText("[3/4] set_000000.json (maxrects_bssf) ...");
    await expect(logBox).toContainText("[4/4] set_000000.json (shelf) ...");
    await page.screenshot({ path: path.join(SHOTS_DIR, "04-run-completed.png"), fullPage: false });

    const completedText = await completedCard.innerText();
    const csvMatch = completedText.match(/[A-Za-z]:\\[^\n\r]+?\.csv|\/[^\n\r]+?\.csv/);
    expect(csvMatch).not.toBeNull();
    const savedCsvPath = csvMatch![0].trim();
    expect(fs.existsSync(savedCsvPath)).toBe(true);
    expect(fs.existsSync(`${savedCsvPath}.layouts`)).toBe(true);

    await page.getByRole("button", { name: "Mở Soi 2D ngay" }).click();
    await expect(page.getByText("STRICT VALID").first()).toBeVisible({ timeout: 10_000 });
    await expect(page.locator("canvas").first()).toBeVisible();

    // Switching back to Chạy file mới must preserve selected files, completed card, and logs.
    await page.getByRole("button", { name: "Chạy file mới", exact: true }).click();
    await expect(summary).toContainText("Đã chọn 2 bài toán");
    await expect(completedCard).toBeVisible();
    await expect(logBox).toContainText("[4/4] set_000000.json (shelf) ...");

    // Clicking the explicit reset button clears the form for another set while keeping solver/preset choice.
    await page.getByRole("button", { name: "Thử file khác" }).first().click();
    await expect(summary).toBeHidden();
    await expect(completedCard).toBeHidden();
    await expect(page.getByRole("button", { name: "shelf", exact: true })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    expect(errs.consoleErrors).toEqual([]);
    expect(errs.pageErrors).toEqual([]);
    expect(errs.failedRequests).toEqual([]);
  });

  test("3. 2D Inspector Download JSON, hover readout, Diff Delta Strip & Mobile 375px", async ({
    page,
  }) => {
    const errs = attachErrorListeners(page);
    await page.goto("/?lang=vi&theme=light");

    await expect(page.locator("tbody tr", { hasText: "set_000000.json" })).toBeVisible();
    await page
      .locator("tbody tr", { hasText: "set_000000.json" })
      .locator("button")
      .first()
      .click();

    await expect(page.getByRole("heading", { name: "Tóm tắt kiểm định" })).toBeVisible();
    await expect(page.getByText("STRICT VALID").first()).toBeVisible();

    const dlLink = page.getByRole("link", { name: "Tải JSON" });
    await expect(dlLink).toBeVisible();
    const href = await dlLink.getAttribute("href");
    expect(href).toMatch(/^\/api\/layouts\/.+\/raw$/);

    const sparrowPill = page.getByRole("button", { name: /^sparrow \(/ });
    await sparrowPill.click();
    await expect(page.getByText("set_000000.json · sparrow")).toBeVisible();

    const canvas = page.locator("canvas").first();
    const box = await canvas.boundingBox();
    expect(box).not.toBeNull();
    await page.mouse.move(box!.x + box!.width * 0.35, box!.y + box!.height * 0.5);
    await expect(page.getByTestId("canvas-hover-readout")).toBeVisible();

    await page.getByRole("button", { name: "So sánh 2 solver" }).click();
    await expect(page.locator("canvas")).toHaveCount(2);
    await expect(page.getByText("ΔSets:")).toBeVisible();
    await expect(page.getByText("ΔWA:")).toBeVisible();
    await expect(page.getByText("ΔUtil:")).toBeVisible();
    await page.screenshot({ path: path.join(SHOTS_DIR, "05-inspector-diff.png"), fullPage: false });

    expect(errs.consoleErrors).toEqual([]);
    expect(errs.pageErrors).toEqual([]);
    expect(errs.failedRequests).toEqual([]);
  });

  test("4. Responsive Mobile (375x812) and Tablet (768x1024) across all 3 tabs with zero horizontal overflow", async ({
    page,
  }) => {
    const errs = attachErrorListeners(page);

    const assertNoOverflow = async () => {
      const overflow = await page.evaluate(() => ({
        scrollW: document.documentElement.scrollWidth,
        innerW: window.innerWidth,
      }));
      expect(overflow.scrollW).toBeLessThanOrEqual(overflow.innerW + 1);
    };

    // --- Mobile 375x812 ---
    await page.setViewportSize({ width: 375, height: 812 });
    await page.goto("/?lang=vi&theme=light");

    const navButtons = page.getByRole("navigation", { name: "Primary tabs" }).getByRole("button");
    await expect(navButtons).toHaveCount(3);
    await expect(navButtons.nth(0)).toBeVisible();
    await expect(navButtons.nth(1)).toBeVisible();
    await expect(navButtons.nth(2)).toBeVisible();

    await expect(page.getByRole("heading", { name: "Bảng xếp hạng solver" })).toBeVisible();
    const firstCard = page.getByTestId("mobile-ranking-card").first();
    await expect(firstCard).toBeVisible();
    await expect(firstCard).toContainText("sparrow");
    await assertNoOverflow();
    await page.screenshot({ path: path.join(SHOTS_DIR, "06-mobile-results.png"), fullPage: false });

    // Open Soi 2D from mobile ranking card button.
    await firstCard.getByRole("button", { name: "Soi 2D" }).click();
    await expect(page.getByRole("heading", { name: "Tóm tắt kiểm định" })).toBeVisible();
    await expect(page.locator("canvas").first()).toBeVisible();
    await assertNoOverflow();
    await page.screenshot({ path: path.join(SHOTS_DIR, "07-mobile-inspector.png"), fullPage: false });

    // Switch to Chạy file mới via mobile bottom tab bar.
    await navButtons.nth(2).click();
    await expect(page.getByRole("heading", { name: "Chạy bài toán mới từ máy" })).toBeVisible();
    await assertNoOverflow();
    await page.screenshot({ path: path.join(SHOTS_DIR, "08-mobile-runner.png"), fullPage: false });

    // --- Tablet 768x1024 ---
    await page.setViewportSize({ width: 768, height: 1024 });
    await navButtons.nth(0).click();
    await expect(page.getByRole("heading", { name: "Bảng xếp hạng solver" })).toBeVisible();
    await assertNoOverflow();
    await page.screenshot({ path: path.join(SHOTS_DIR, "09-tablet-results.png"), fullPage: false });

    await navButtons.nth(1).click();
    await expect(page.getByRole("heading", { name: "Tóm tắt kiểm định" })).toBeVisible();
    await assertNoOverflow();
    await page.screenshot({ path: path.join(SHOTS_DIR, "10-tablet-inspector.png"), fullPage: false });

    expect(errs.consoleErrors).toEqual([]);
    expect(errs.pageErrors).toEqual([]);
    expect(errs.failedRequests).toEqual([]);
  });
});
