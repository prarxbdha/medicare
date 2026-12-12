// Device notifications and spoken reminders.
import { inTauri } from "./api.js";

let plugin = null;
async function notif() {
  if (!inTauri) return null;
  if (!plugin) plugin = await import("@tauri-apps/plugin-notification");
  return plugin;
}

const isMobile = /Android|iPhone|iPad/i.test(navigator.userAgent);

export async function ensurePermission() {
  const n = await notif();
  if (n) {
    let ok = await n.isPermissionGranted();
    if (!ok) ok = (await n.requestPermission()) === "granted";
    return ok;
  }
  if ("Notification" in window) {
    if (Notification.permission === "granted") return true;
    return (await Notification.requestPermission()) === "granted";
  }
  return false;
}

export function doseText(d) {
  const unit = { Tablet: "tablet", Capsule: "capsule", Syrup: "ml", Drops: "drops", Injection: "injection", Ointment: "application" }[d.form] || "";
  const meal = d.meal === "before" ? ", before food" : d.meal === "after" ? ", after food" : d.meal === "with" ? ", with food" : "";
  return `${d.qty} ${unit} ${d.name}${d.strength ? " " + d.strength : ""}${meal}`.replace(/\s+/g, " ").trim();
}

/** Show a notification now. */
export async function notifyNow(title, body) {
  const n = await notif();
  if (n) { if (await n.isPermissionGranted()) n.sendNotification({ title, body }); return; }
  if ("Notification" in window && Notification.permission === "granted") new Notification(title, { body });
}

/**
 * On Android, hand the next 24 hours of reminders to the system so they
 * fire even when the app is closed. (Desktop has no scheduled notifications;
 * there the open app checks every 20 seconds instead.)
 */
export async function scheduleUpcoming(doses) {
  const n = await notif();
  if (!n || !isMobile || !(await n.isPermissionGranted())) return;
  try {
    const pending = await n.pending();
    if (pending.length) await n.cancel(pending.map((p) => p.id));
    for (const d of doses) {
      n.sendNotification({
        id: d.id,
        title: "Time for your medicine",
        body: doseText(d),
        schedule: n.Schedule.at(new Date(d.due_at.replace(" ", "T")), false, true),
      });
    }
  } catch (err) {
    console.warn("Could not schedule notifications", err);
  }
}

/** Speak a reminder aloud, if the device supports it. */
export function speak(text) {
  if (!("speechSynthesis" in window)) return false;
  window.speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.rate = 0.85;
  u.lang = "en-IN";
  window.speechSynthesis.speak(u);
  return true;
}
