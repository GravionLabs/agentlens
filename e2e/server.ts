import { startServer } from "../scripts/screenshots/app.mjs";

/** Not the port of `pnpm start` or of `pnpm screenshots`. */
const PORT = 1432;

/** One dev server of the demo for the whole run; the returned function stops it. */
export default async function () {
  const server = await startServer(PORT);
  process.env["E2E_URL"] = server.url;
  return server.stop;
}
