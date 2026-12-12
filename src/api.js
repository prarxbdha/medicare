// One place for every call to the Rust side.
// Inside the Tauri app these go to src-tauri/src/lib.rs.
// In a normal browser (`npm run dev`) they go to a small preview store
// (src/preview-store.js) so the screens can be tried without building Rust.

import { invoke } from "@tauri-apps/api/core";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let preview = null;
async function call(cmd, args = {}) {
  if (inTauri) return invoke(cmd, args);
  if (!preview) preview = await import("./preview-store.js");
  return preview.handle(cmd, args);
}

export const api = {
  getSettings: () => call("get_settings"),
  saveSettings: (settings) => call("save_settings", { settings }),
  parseNotation: (notation) => call("parse_notation", { notation }),
  parsePrescription: (text) => call("parse_prescription", { text }),
  saveMedicine: (medicine, confirmed) => call("save_medicine", { medicine, confirmed }),
  deleteMedicine: (id) => call("delete_medicine", { id }),
  listMedicines: () => call("list_medicines"),
  today: () => call("today"),
  upcoming: () => call("upcoming"),
  respond: (doseId, action) => call("respond", { doseId, action }),
  history: (days) => call("history", { days }),
  closeAlert: (id, status) => call("close_alert", { id, status }),
  smsStatus: (request) => call("sms_status", { request }),
  smsTest: () => call("sms_test"),
};
