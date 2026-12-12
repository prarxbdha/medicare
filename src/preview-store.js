// BROWSER PREVIEW ONLY.
// A small stand-in for the Rust backend so `npm run dev` works in a normal
// browser. It follows the same rules as src-tauri/src/db.rs and schedule.rs,
// but the real app always uses the Rust + SQLite version.

const KEY = "medicare-preview";
const DEFAULT_SETTINGS = {
  onboarded: false, user_name: "", caregiver_name: "", caregiver_phone: "",
  grace_minutes: 30, miss_threshold: 2, snooze_minutes: 10, voice: true, auto_sms: false,
  morning: "08:00", afternoon: "13:00", evening: "18:00", night: "21:00",
};

let mem = null;
function load() {
  if (mem) return mem;
  try { mem = JSON.parse(localStorage.getItem(KEY)); } catch { mem = null; }
  mem ||= { settings: { ...DEFAULT_SETTINGS }, meds: [], doses: [], events: [], alerts: [], meta: {}, seq: 1 };
  return mem;
}
function save() { try { localStorage.setItem(KEY, JSON.stringify(mem)); } catch { /* preview only */ } }
const id = () => load().seq++;

const pad = (n) => String(n).padStart(2, "0");
const dateStr = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const fmt = (d) => `${dateStr(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
const parseDt = (s) => new Date(s.replace(" ", "T"));
const addMin = (d, m) => new Date(d.getTime() + m * 60000);
const atTime = (day, hm) => { const [h, m] = hm.split(":").map(Number); const d = new Date(day); d.setHours(h, m, 0, 0); return d; };

// ---------- notation (mirrors schedule.rs) ----------
const BEFORE = /\b(AC|before\s+(?:food|meals?|breakfast|lunch|dinner)|empty\s+stomach)\b/i;
const AFTER = /\b(PC|after\s+(?:food|meals?|breakfast|lunch|dinner))\b/i;
const DIGITS = /^\s*(\d+(?:\.\d+)?|½|1\/2)(?:\s*[-–]\s*(\d+(?:\.\d+)?|½|1\/2)){2,3}\s*$/;
const DIGITS_ANY = /(?:^|[\s(])((?:\d(?:\.\d)?|½|1\/2)(?:\s*[-–]\s*(?:\d(?:\.\d)?|½|1\/2)){2,3})(?:$|[\s)])/;
const FREQ = /\b(OD|QD|BD|BID|TDS|TID|QID|QDS|HS|SOS|PRN|ONCE DAILY|TWICE DAILY|THRICE DAILY)\b/i;
const FORM = /^\s*(?:\d+[.)]\s*)?(TAB(?:LET)?S?|CAP(?:SULE)?S?|SYP|SYR(?:UP)?|INJ|DROPS?|OINT(?:MENT)?)\.?\s+/i;
const STRENGTH = /\b(\d+(?:\.\d+)?\s*(?:mg|mcg|g|ml|iu|%))\b/i;
const DAYS = /(?:[x×*]\s*(\d{1,3})\s*(?:days?|d)\b|\bfor\s+(\d{1,3})\s*days?\b|\b(\d{1,3})\s*days?\b)/i;

function parseNotation(input) {
  const text = input.trim();
  const meal = BEFORE.test(text) ? "before" : AFTER.test(text) ? "after" : "";
  const core = text.replace(new RegExp(AFTER, "gi"), "").replace(new RegExp(BEFORE, "gi"), "").trim();
  let slots = [], as_needed = false, recognised = true;
  if (DIGITS.test(core)) {
    const parts = core.match(/\d+(?:\.\d+)?|½|1\/2/g).map((q) => (q === "½" || q === "0.5" ? "1/2" : q));
    const order = parts.length === 4 ? ["morning", "afternoon", "evening", "night"] : ["morning", "afternoon", "night"];
    parts.forEach((q, i) => { if (q !== "0" && order[i]) slots.push({ slot: order[i], qty: q }); });
  } else {
    const m = core.toUpperCase().match(FREQ);
    const map = { OD: ["morning"], QD: ["morning"], "ONCE DAILY": ["morning"], BD: ["morning", "night"], BID: ["morning", "night"],
      "TWICE DAILY": ["morning", "night"], TDS: ["morning", "afternoon", "night"], TID: ["morning", "afternoon", "night"],
      "THRICE DAILY": ["morning", "afternoon", "night"], QID: ["morning", "afternoon", "evening", "night"],
      QDS: ["morning", "afternoon", "evening", "night"], HS: ["night"] };
    if (!m) recognised = false;
    else if (m[1] === "SOS" || m[1] === "PRN") as_needed = true;
    else slots = map[m[1]].map((slot) => ({ slot, qty: "1" }));
  }
  let meaning = "";
  if (recognised) {
    meaning = as_needed ? "Only when needed (no fixed time)" : slots.map((s) => `${s.qty} in the ${s.slot}`).join(", ");
    if (meaning && !as_needed && meal) meaning += meal === "before" ? ", before food" : ", after food";
  }
  return { slots, as_needed, meal, meaning, recognised };
}

function parsePrescription(text) {
  const out = [];
  text = text.replace(/(\d)\s*m[I1|]\b/g, "$1 ml");
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.length < 3) continue;
    const fm = line.match(FORM), dg = line.match(DIGITS_ANY), wd = line.match(FREQ);
    if (!fm && !dg && !wd) continue;
    const s = { form: "Tablet", name: "", strength: "", notation: "", meal: "", days: null, source_line: line };
    let rest = line;
    if (fm) {
      const u = fm[1].toUpperCase();
      s.form = u.startsWith("CAP") ? "Capsule" : u.startsWith("SY") ? "Syrup" : u.startsWith("INJ") ? "Injection"
        : u.startsWith("DROP") ? "Drops" : u.startsWith("OINT") ? "Ointment" : "Tablet";
      rest = line.slice(fm[0].length);
    }
    const cuts = [STRENGTH, FREQ, DAYS, BEFORE, AFTER].map((r) => rest.search(r)).filter((i) => i >= 0);
    const dRest = rest.match(DIGITS_ANY);
    if (dRest) cuts.push(dRest.index + dRest[0].indexOf(dRest[1]));
    const cut = cuts.length ? Math.min(...cuts) : rest.length;
    s.name = rest.slice(0, cut).trim().replace(/^[-,:.\s]+|[-,:.\s]+$/g, "");
    if (!s.name && !fm) continue;
    const st = rest.match(STRENGTH); if (st) s.strength = st[1];
    if (dg) s.notation = dg[1].replace(/–/g, "-").replace(/\s/g, "");
    else if (wd) s.notation = wd[1].toUpperCase();
    s.meal = BEFORE.test(line) ? "before" : AFTER.test(line) ? "after" : "";
    const dm = line.match(DAYS); if (dm) s.days = Number(dm[1] || dm[2] || dm[3]);
    out.push(s);
  }
  return out;
}

// ---------- doses (mirrors db.rs) ----------
function generate(now) {
  const db = load();
  const today = new Date(now); today.setHours(0, 0, 0, 0);
  let from = db.meta.generated_through ? parseDt(db.meta.generated_through + " 00:00:00") : new Date(today);
  const weekAgo = new Date(today); weekAgo.setDate(weekAgo.getDate() - 7);
  if (from < weekAgo) from = weekAgo;
  if (from > today) from = new Date(today);
  const last = new Date(today); last.setDate(last.getDate() + 1);
  for (let day = new Date(from); day <= last; day.setDate(day.getDate() + 1)) {
    const ds = dateStr(day);
    for (const m of db.meds.filter((m) => m.active && !m.as_needed)) {
      const start = parseDt(m.start_date + " 00:00:00");
      if (day < start) continue;
      if (m.days) { const end = new Date(start); end.setDate(end.getDate() + m.days); if (day >= end) continue; }
      for (const t of m.times) {
        const due = atTime(day, t.time);
        if (due < parseDt(m.verified_at)) continue;
        if (db.doses.some((d) => d.medicine_id === m.id && d.date === ds && d.time === t.time)) continue;
        db.doses.push({ id: id(), medicine_id: m.id, date: ds, time: t.time, qty: t.qty, due_at: fmt(due),
          status: "pending", responded_at: null, postpone_count: 0 });
      }
    }
  }
  db.meta.generated_through = dateStr(last);
}

function missesInRow() {
  const db = load();
  const reset = db.meta.alert_reset_at || "0000";
  const final = db.doses.filter((d) => ["taken", "missed", "unconfirmed"].includes(d.status) && d.due_at > reset)
    .sort((a, b) => (b.due_at.localeCompare(a.due_at)) || b.id - a.id);
  let count = 0, last = null;
  for (const d of final) {
    if (d.status === "taken") break;
    if (!last) { const m = db.meds.find((m) => m.id === d.medicine_id); last = `${m?.name} at ${d.time}`; }
    count++;
  }
  return [count, last];
}

function refresh(now) {
  const db = load();
  generate(now);
  const cutoff = fmt(addMin(now, -db.settings.grace_minutes));
  for (const d of db.doses) {
    if ((d.status === "pending" || d.status === "postponed") && d.due_at <= cutoff) {
      d.status = "unconfirmed";
      db.events.push({ id: id(), dose_id: d.id, action: "unconfirmed", at: fmt(now) });
    }
  }
  if (!db.alerts.some((a) => a.status === "open")) {
    const [count, last] = missesInRow();
    if (count >= db.settings.miss_threshold) {
      const who = db.settings.user_name.trim() || "Your family member";
      db.alerts.push({ id: id(), created_at: fmt(now), miss_count: count, status: "open",
        message: `MediCare alert: ${who} has missed or not confirmed ${count} medicine reminders in a row. Most recent: ${last}. Please check on them.` });
    }
  }
  save();
}

function view(d, now) {
  const db = load();
  const m = db.meds.find((m) => m.id === d.medicine_id) || {};
  let state = d.status;
  if (d.status === "pending" || d.status === "postponed") {
    const due = parseDt(d.due_at);
    state = now < due ? (d.status === "postponed" ? "postponed" : "upcoming")
      : now < addMin(due, db.settings.grace_minutes) ? "due" : "unconfirmed";
  }
  return { ...d, name: m.name, form: m.form, strength: m.strength, meal: m.meal, state };
}

function check(cond, msg) { if (!cond) throw msg; }
const HM = /^([01]\d|2[0-3]):[0-5]\d$/;

export async function handle(cmd, a) {
  const db = load();
  const now = new Date();
  switch (cmd) {
    case "get_settings": return { ...DEFAULT_SETTINGS, ...db.settings };
    case "sms_status": return { supported: false, permission: "unsupported" };
    case "sms_test": throw "Automatic SMS works only on Android phones";
    case "save_settings": {
      const s = a.settings;
      for (const t of [s.morning, s.afternoon, s.evening, s.night]) check(HM.test(t), `'${t}' is not a time like 08:30`);
      check(s.grace_minutes >= 5 && s.grace_minutes <= 240, "Grace period must be between 5 and 240 minutes");
      check(s.miss_threshold >= 1 && s.miss_threshold <= 10, "Alert threshold must be between 1 and 10");
      db.settings = { ...s }; save(); return s;
    }
    case "parse_notation": {
      const r = parseNotation(a.notation);
      return { ...r, times: r.slots.map((s) => ({ time: db.settings[s.slot], qty: s.qty })) };
    }
    case "parse_prescription": return parsePrescription(a.text);
    case "save_medicine": {
      check(a.confirmed, "Please check the details and tick 'I have checked' before saving");
      const m = { ...a.medicine };
      check(m.name.trim(), "Please enter the medicine name");
      check(/^\d{4}-\d{2}-\d{2}$/.test(m.start_date), "Start date is not valid");
      check(m.as_needed || m.times.length, "Add at least one time, or mark it as 'only when needed'");
      for (const t of m.times) { check(HM.test(t.time), `'${t.time}' is not a time like 08:30`); check(String(t.qty).trim(), "Each time needs a quantity"); }
      check(m.days == null || m.days >= 1, "Number of days must be 1 or more");
      m.verified_at = fmt(now);
      if (!m.id) { m.id = id(); db.meds.push(m); }
      else {
        db.meds = db.meds.map((x) => (x.id === m.id ? m : x));
        db.doses = db.doses.filter((d) => !(d.medicine_id === m.id && ["pending", "postponed"].includes(d.status) && d.due_at > fmt(now)));
      }
      generate(now); save(); return m.id;
    }
    case "delete_medicine": {
      db.meds = db.meds.filter((m) => m.id !== a.id);
      const gone = new Set(db.doses.filter((d) => d.medicine_id === a.id).map((d) => d.id));
      db.doses = db.doses.filter((d) => !gone.has(d.id));
      db.events = db.events.filter((e) => !gone.has(e.dose_id));
      save(); return null;
    }
    case "list_medicines": return [...db.meds].sort((x, y) => (y.active - x.active) || x.name.localeCompare(y.name));
    case "today": {
      refresh(now);
      const sort = (x, y) => x.time.localeCompare(y.time) || x.name.localeCompare(y.name);
      const doses = db.doses.filter((d) => d.date === dateStr(now)).map((d) => view(d, now)).sort(sort);
      const due = db.doses.filter((d) => ["pending", "postponed"].includes(d.status) && d.due_at <= fmt(now))
        .map((d) => view(d, now)).filter((d) => d.state === "due").sort((x, y) => x.due_at.localeCompare(y.due_at));
      const upcoming = doses.filter((d) => d.state === "upcoming" || d.state === "postponed").sort((x, y) => x.due_at.localeCompare(y.due_at));
      return { now: fmt(now), doses, due, next: due[0] || upcoming[0] || null, misses_in_row: missesInRow()[0],
        alert: db.alerts.filter((x) => x.status === "open").at(-1) || null };
    }
    case "upcoming": {
      generate(now);
      const lim = fmt(addMin(now, 24 * 60));
      return db.doses.filter((d) => ["pending", "postponed"].includes(d.status) && d.due_at > fmt(now) && d.due_at <= lim)
        .map((d) => view(d, now)).sort((x, y) => x.due_at.localeCompare(y.due_at));
    }
    case "respond": {
      const d = db.doses.find((d) => d.id === a.doseId);
      check(d, "Dose not found");
      check(["taken", "missed", "postpone"].includes(a.action), `Unknown action '${a.action}'`);
      if (a.action === "postpone") {
        d.status = "postponed"; d.due_at = fmt(addMin(now, db.settings.snooze_minutes)); d.postpone_count++;
      } else d.status = a.action;
      d.responded_at = fmt(now);
      db.events.push({ id: id(), dose_id: d.id, action: a.action === "postpone" ? "postponed" : a.action, at: fmt(now) });
      refresh(now); return null;
    }
    case "history": {
      const since = fmt(addMin(now, -a.days * 24 * 60));
      return db.events.filter((e) => e.at >= since).sort((x, y) => y.at.localeCompare(x.at) || y.id - x.id).map((e) => {
        const d = db.doses.find((d) => d.id === e.dose_id) || {};
        const m = db.meds.find((m) => m.id === d.medicine_id) || {};
        return { at: e.at, action: e.action, name: m.name, qty: d.qty, form: m.form, scheduled: `${d.date} ${d.time}` };
      });
    }
    case "close_alert": {
      check(["sent", "dismissed"].includes(a.status), "Unknown alert status");
      const al = db.alerts.find((x) => x.id === a.id);
      if (al) { al.status = a.status; al.handled_at = fmt(now); }
      db.meta.alert_reset_at = fmt(now); save(); return null;
    }
    default: throw `Unknown command ${cmd}`;
  }
}
