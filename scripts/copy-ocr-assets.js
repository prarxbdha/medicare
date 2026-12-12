// Copies the OCR engine and English language data into public/ocr so that
// prescription scanning works fully offline (no CDN downloads at runtime).
// Runs automatically after `npm install`.
import { cpSync, mkdirSync, existsSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const nm = join(root, "node_modules");
const out = join(root, "public", "ocr");
mkdirSync(join(out, "core"), { recursive: true });
mkdirSync(join(out, "lang"), { recursive: true });

cpSync(join(nm, "tesseract.js", "dist", "worker.min.js"), join(out, "worker.min.js"));

const coreDir = join(nm, "tesseract.js-core");
for (const f of readdirSync(coreDir)) {
  if (f.endsWith("lstm.wasm.js")) cpSync(join(coreDir, f), join(out, "core", f));
}

const lang = join(nm, "@tesseract.js-data", "eng", "4.0.0_best_int", "eng.traineddata.gz");
if (existsSync(lang)) {
  cpSync(lang, join(out, "lang", "eng.traineddata.gz"));
} else {
  console.warn("English OCR data not found; prescription scanning will not work offline.");
}
console.log("OCR assets copied to public/ocr");
