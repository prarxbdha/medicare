// Prescription OCR with Tesseract, running entirely on the device.
// The engine and English data are served from public/ocr (copied there by
// scripts/copy-ocr-assets.js), so no internet is needed.
import { createWorker } from "tesseract.js";

let workerPromise = null;

function getWorker(onProgress) {
  if (!workerPromise) {
    const base = new URL("ocr/", document.baseURI).href;
    workerPromise = createWorker("eng", 1, {
      workerPath: base + "worker.min.js",
      corePath: base + "core/",
      langPath: base + "lang",
      cacheMethod: "none",
      logger: (m) => onProgress && onProgress(m),
    });
  }
  return workerPromise;
}

/** Read the text from a prescription photo. Returns plain text. */
export async function readPrescription(file, onProgress) {
  const worker = await getWorker(onProgress);
  const { data } = await worker.recognize(file);
  return data.text || "";
}
