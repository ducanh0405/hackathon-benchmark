# `dashboard/e2e/` — Playwright End-to-End Tests

Browser automation tests targeting `http://127.0.0.1:5173/` (`playwright.config.ts`, local Chrome channel).

- `user-journey.spec.ts` — Verifies the 3 minimalist tabs, `VI | EN` + `Light | Dark` toggles, importing `.json` -> running `shelf` -> saving CSV & `.layouts/` on disk -> `2D Inspector` (`STRICT VALID`), Diff Delta Strip, and Mobile (`375×812`) + Tablet (`768×1024`) responsiveness with zero horizontal overflow or console/HTTP errors.

Run with `pnpm --dir dashboard test:e2e` while `.\scripts\dev.ps1` is active.
