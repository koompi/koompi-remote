// Runs the products list validator's self-check (src/lib/koompiProducts.check.ts)
// in Node through Vite, which handles the TypeScript, the JSON import and
// import.meta.env as the app's build does. No browser, no network.
import { fileURLToPath } from "node:url";
import { runnerImport } from "vite";

const file = fileURLToPath(new URL("../src/lib/koompiProducts.check.ts", import.meta.url));
const { module } = await runnerImport(file, { configFile: false, logLevel: "error" });
const failures = module.checkKoompiProducts();
if (failures.length > 0) {
  for (const failure of failures) console.error(`FAIL ${failure}`);
  process.exit(1);
}
console.log("koompi-products validator: all checks pass");
