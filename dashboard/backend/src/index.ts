import { createApp } from "./app.js";

const port = Number(process.env.PORT ?? 3001);
const { app, paths } = createApp();

app.listen(port, "127.0.0.1", () => {
  console.log(`GL-Tech Nesting Bench API listening on http://127.0.0.1:${port}`);
  console.log(`Repository root: ${paths.repoRoot}`);
});
