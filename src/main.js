// MediCare screens. Plain JavaScript, no framework: each screen is a
// function that returns HTML, and one click/input handler reads data-* attributes.
import "./style.css";
import { api, inTauri } from "./api.js";
import { ensurePermission, notifyNow, scheduleUpcoming, speak, doseText } from "./notify.js";

const app = document.getElementById("app");

// ---------------- state ----------------
const state = {
  screen: "loading",
  settings: null,
  today: null,
  meds: [],
  history: [],
  draft: null,          // medicine being added or edited
  draftConfirmed: false,
  draftNote: "",        // message about the parsed notation
  scan: null,           // { image, progress, text, suggestions, busy }
  error: "",
  overlay: null,        // dose list shown full screen
  confirmDelete: null,
};
const announced = new Set();

// ---------------- helpers ----------------
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pad = (n) => String(n).padStart(2, "0");
const todayStr = () => { const d = new Date(); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; };

function time12(hm) {
  if (!hm) return "";
  let [h, m] = hm.slice(0, 5).split(":").map(Number);
  const ap = h >= 12 ? "PM" : "AM";
  h = h % 12 || 12;
  return `${h}:${pad(m)} ${ap}`;
}
const dtTime = (s) => time12(s.slice(11, 16));
function dayLabel(dateS) {
  const d = new Date(dateS + "T00:00:00");
  const t = new Date(); t.setHours(0, 0, 0, 0);
  const diff = Math.round((t - d) / 86400000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  return d.toLocaleDateString("en-IN", { weekday: "long", day: "numeric", month: "long" });
}
const mealText = (m) => ({ before: "Before food", after: "After food", with: "With food" }[m] || "");
const unitFor = (form, qty) => {
  const one = qty === "1" || qty === "1/2";
  return { Tablet: one ? "tablet" : "tablets", Capsule: one ? "capsule" : "capsules", Syrup: "ml", Drops: "drops",
    Injection: one ? "injection" : "injections", Ointment: "application" }[form] || "";
};
const greeting = () => { const h = new Date().getHours(); return h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : "Good evening"; };
const errText = (e) => (typeof e === "string" ? e : e?.message || "Something went wrong");

const ICON = {
  today: '<path d="M4 6h16v14H4z"/><path d="M4 10h16M8 3v4M16 3v4"/>',
  pill: '<rect x="3" y="8" width="18" height="8" rx="4"/><path d="M12 8v8"/>',
  history: '<path d="M4 12a8 8 0 1 0 2.4-5.7"/><path d="M4 4v4h4"/><path d="M12 8v4l3 2"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1 7 17M17 7l2.1-2.1"/>',
  check: '<path d="M4 12.5l5 5L20 6.5"/>',
  x: '<path d="M6 6l12 12M18 6 6 18"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  camera: '<path d="M3 8h4l2-3h6l2 3h4v11H3z"/><circle cx="12" cy="13" r="3.5"/>',
  pen: '<path d="M4 20l1-5L16 4l4 4L9 19z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  bell: '<path d="M6 16V11a6 6 0 0 1 12 0v5l2 2H4z"/><path d="M10 20a2 2 0 0 0 4 0"/>',
  speaker: '<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11"/>',
  phone: '<path d="M5 3h4l2 5-2.5 1.5a11 11 0 0 0 6 6L16 13l5 2v4a2 2 0 0 1-2 2A17 17 0 0 1 3 5a2 2 0 0 1 2-2z"/>',
  alert: '<path d="M12 3 2 20h20z"/><path d="M12 10v4M12 17v.5"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  back: '<path d="M15 5l-7 7 7 7"/>',
};
const icon = (n) => `<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICON[n]}</svg>`;

const STATE_LABEL = {
  taken: [icon("check"), "Taken"], missed: [icon("x"), "Missed"], unconfirmed: [icon("x"), "Not confirmed"],
  upcoming: [icon("clock"), "Coming up"], postponed: [icon("clock"), "Later"], due: [icon("bell"), "Take now"],
};
const tag = (st) => `<span class="tag ${st}">${STATE_LABEL[st]?.[0] || ""}${STATE_LABEL[st]?.[1] || st}</span>`;

function toast(msg) {
  document.querySelector(".toast")?.remove();
  const t = document.createElement("div");
  t.className = "toast"; t.setAttribute("role", "status"); t.textContent = msg;
  document.body.appendChild(t);
  setTimeout(() => t.remove(), 3500);
}

function applyTextSize() {
  let xl = false;
  try { xl = localStorage.getItem("medicare-text") === "xl"; } catch { /* ignore */ }
  document.documentElement.classList.toggle("text-xl", xl);
}

// ---------------- data ----------------
async function loadToday() {
  state.today = await api.today();
  const due = state.today.due || [];
  const fresh = due.filter((d) => !announced.has(`${d.id}@${d.due_at}`));
  if (fresh.length && state.screen !== "onboarding") {
    fresh.forEach((d) => announced.add(`${d.id}@${d.due_at}`));
    openReminder(due);
  }
  scheduleUpcoming(await api.upcoming());
}

function openReminder(doses) {
  state.overlay = doses;
  render();
  const words = doses.map((d) => `${d.qty} ${unitFor(d.form, d.qty)} of ${d.name}${d.meal ? ", " + mealText(d.meal).toLowerCase() : ""}`).join(". ");
  const name = state.settings?.user_name ? `${state.settings.user_name}, ` : "";
  if (state.settings?.voice) speak(`${name}it is time for your medicine. Please take ${words}.`);
  if (!/Android|iPhone/i.test(navigator.userAgent)) notifyNow("Time for your medicine", doses.map(doseText).join("\n"));
}

async function go(screen) {
  state.error = "";
  state.confirmDelete = null;
  state.screen = screen;
  try {
    if (screen === "home") await loadToday();
    if (screen === "meds") state.meds = await api.listMedicines();
    if (screen === "history") { state.history = await api.history(7); await loadToday(); }
  } catch (e) { state.error = errText(e); }
  render();
  window.scrollTo(0, 0);
}

// ---------------- screens ----------------
function topbar() {
  const now = new Date();
  return `<header class="topbar"><span class="brand">MediCare</span><span class="clock" id="clock">${time12(`${pad(now.getHours())}:${pad(now.getMinutes())}`)}</span></header>`;
}

function tabs() {
  const t = (id, ic, label) => `<button data-go="${id}" ${state.screen === id || (id === "meds" && state.screen === "add") ? 'aria-current="page"' : ""}>${icon(ic)}${label}</button>`;
  return `<nav class="tabs" aria-label="Main">${t("home", "today", "Today")}${t("meds", "pill", "Medicines")}${t("history", "history", "History")}${t("settings", "settings", "Settings")}</nav>`;
}

const previewNote = () => (inTauri ? "" : `<div class="preview-note">Browser preview: data is kept in this browser only. Run <b>npm run tauri dev</b> for the real app with SQLite.</div>`);

function screenOnboarding() {
  const s = state.settings;
  return `<main>
    ${previewNote()}
    <h1>Welcome to MediCare</h1>
    <p class="big">Your medicine reminder. It reminds you, speaks the reminder aloud, and keeps a record. It never changes what your doctor prescribed.</p>
    <form id="onboard">
      <label class="field"><span>Your name</span><input type="text" name="user_name" value="${esc(s.user_name)}" autocomplete="name" required></label>
      <h2>Caregiver</h2>
      <p>If reminders are missed several times in a row, MediCare will help you message this person.</p>
      <label class="field"><span>Caregiver's name</span><input type="text" name="caregiver_name" value="${esc(s.caregiver_name)}"></label>
      <label class="field"><span>Caregiver's mobile number</span><input type="tel" name="caregiver_phone" value="${esc(s.caregiver_phone)}" inputmode="tel" placeholder="98xxxxxxxx"></label>
      <h2>Your usual times</h2>
      <p>Used for prescriptions like 1-0-1 or BD. You can change them later.</p>
      ${timeFields(s)}
      ${state.error ? `<div class="error" role="alert">${esc(state.error)}</div>` : ""}
      <button class="btn primary" type="submit">Start using MediCare</button>
    </form>
  </main>`;
}

function timeFields(s) {
  return `<div class="grid2">
    <label class="field"><span>Morning</span><input type="time" name="morning" value="${esc(s.morning)}" required></label>
    <label class="field"><span>Afternoon</span><input type="time" name="afternoon" value="${esc(s.afternoon)}" required></label>
    <label class="field"><span>Evening</span><input type="time" name="evening" value="${esc(s.evening)}" required></label>
    <label class="field"><span>Night</span><input type="time" name="night" value="${esc(s.night)}" required></label>
  </div>`;
}

function doseButtons(d) {
  return `<div class="grid2" style="margin-top:.8rem">
      <button class="btn primary" style="grid-column:1/-1" data-respond="taken" data-id="${d.id}">${icon("check")} I took it</button>
      <button class="btn" data-respond="postpone" data-id="${d.id}">${icon("clock")} Later</button>
      <button class="btn" data-respond="missed" data-id="${d.id}">${icon("x")} Skipped</button>
    </div>`;
}

function alertCard(a) {
  const s = state.settings;
  const who = s.caregiver_name || "your caregiver";
  return `<section class="card inverse" role="alert">
    <h2 style="margin-top:0">${icon("alert")} ${a.miss_count} reminders missed in a row</h2>
    <p>Let ${esc(who)} know, so they can check on you.</p>
    ${state.today?.sms_problem ? `<p class="bold">${esc(state.today.sms_problem)}</p>` : ""}
    ${s.caregiver_phone ? `
      <button class="btn primary" data-alert="sms" data-id="${a.id}">${icon("phone")} Send SMS to ${esc(who)}</button>
      <button class="btn" data-alert="whatsapp" data-id="${a.id}">Send on WhatsApp</button>`
      : `<button class="btn primary" data-go="settings">Add caregiver's number</button>`}
    <button class="btn" data-alert="dismiss" data-id="${a.id}">Not now</button>
  </section>`;
}

function screenHome() {
  const t = state.today;
  const s = state.settings;
  const date = new Date().toLocaleDateString("en-IN", { weekday: "long", day: "numeric", month: "long" });
  let html = `<main>${previewNote()}<h1>${greeting()}${s.user_name ? ", " + esc(s.user_name) : ""}</h1><p class="big">${date}</p>`;
  if (state.error) html += `<div class="error" role="alert">${esc(state.error)}</div>`;
  if (!t) return html + "</main>";
  if (t.alert) html += alertCard(t.alert);

  if (t.due.length) {
    for (const d of t.due) {
      html += `<section class="card inverse">
        <div class="label">Take now</div>
        <div class="med" style="font-size:2rem;font-weight:700;line-height:1.1;margin:.3rem 0">${esc(d.name)}${d.strength ? ` <span style="font-size:1.3rem">${esc(d.strength)}</span>` : ""}</div>
        <p class="big">${esc(d.qty)} ${unitFor(d.form, d.qty)}${d.meal ? " · " + mealText(d.meal) : ""}</p>
        <p>Due at ${dtTime(d.due_at)}${d.date !== todayStr() ? " (yesterday)" : ""}</p>
        ${doseButtons(d)}
      </section>`;
    }
  } else if (t.next) {
    const n = t.next;
    html += `<section class="card">
      <div class="label">Next medicine</div>
      <div class="huge" style="margin:.4rem 0">${dtTime(n.due_at)}</div>
      <h3 style="font-size:1.5rem">${esc(n.name)} ${esc(n.strength)}</h3>
      <p class="big">${esc(n.qty)} ${unitFor(n.form, n.qty)}${n.meal ? " · " + mealText(n.meal) : ""}</p>
      ${n.date !== todayStr() ? "<p>Tomorrow</p>" : ""}
    </section>`;
  } else {
    html += `<section class="card dashed"><h2 style="margin-top:0">No more medicines today</h2>
      <p>Add a medicine to get reminders.</p></section>`;
  }

  html += `<button class="btn primary" data-go="add">${icon("plus")} Add a medicine</button>`;
  html += `<h2>Today</h2>`;
  if (!t.doses.length) html += `<p>Nothing scheduled today.</p>`;
  else {
    html += `<section class="card">` + t.doses.map((d) => `
      <div class="dose">
        <div class="time">${time12(d.time)}</div>
        <div><div class="what">${esc(d.name)}</div>
          <div>${esc(d.qty)} ${unitFor(d.form, d.qty)}${d.meal ? " · " + mealText(d.meal) : ""}</div>
          ${tag(d.state)}${d.state === "postponed" ? ` <span class="small">until ${dtTime(d.due_at)}</span>` : ""}
          ${d.responded_at && d.status !== "postponed" ? `<div class="small">Recorded at ${dtTime(d.responded_at)}</div>` : ""}
          ${d.state === "unconfirmed" || d.state === "missed" ? `<button class="btn slim" style="margin-top:.4rem" data-respond="taken" data-id="${d.id}">${icon("check")} I took it late</button>` : ""}
        </div>
      </div>`).join("") + `</section>`;
  }
  return html + "</main>";
}

function scheduleSummary(m) {
  if (m.as_needed) return "Only when needed";
  return m.times.map((t) => `${time12(t.time)} — ${esc(t.qty)} ${unitFor(m.form, t.qty)}`).join("<br>");
}
function courseText(m) {
  if (!m.days) return "Every day, ongoing";
  const end = new Date(m.start_date + "T00:00:00");
  end.setDate(end.getDate() + m.days - 1);
  return `${m.days} days, until ${end.toLocaleDateString("en-IN", { day: "numeric", month: "long" })}`;
}

function screenMeds() {
  let html = `<main>${previewNote()}<h1>Medicines</h1>
    <button class="btn primary" data-go="add">${icon("plus")} Add a medicine</button>`;
  if (state.error) html += `<div class="error" role="alert">${esc(state.error)}</div>`;
  if (!state.meds.length) html += `<section class="card dashed mt"><p class="big">No medicines yet.</p><p>Scan a prescription or type the details in.</p></section>`;
  for (const m of state.meds) {
    const del = state.confirmDelete === m.id;
    html += `<section class="card mt">
      <h2 style="margin-top:0">${esc(m.name)} ${esc(m.strength)}</h2>
      <p>${esc(m.form)}${m.notation ? ` · <b>${esc(m.notation)}</b>` : ""}${m.meal ? ` · ${mealText(m.meal)}` : ""}</p>
      <p class="big bold">${scheduleSummary(m)}</p>
      <p>${courseText(m)}</p>
      ${m.notes ? `<p class="small">${esc(m.notes)}</p>` : ""}
      ${del ? `<div class="card inverse" style="margin:.6rem 0 0"><p class="big bold">Delete ${esc(m.name)} and its history?</p>
          <div class="row"><button class="btn primary" data-del-yes="${m.id}">${icon("trash")} Yes, delete</button><button class="btn" data-del-no>No</button></div></div>`
        : `<div class="row"><button class="btn" data-edit="${m.id}">${icon("pen")} Edit</button><button class="btn" data-del="${m.id}">${icon("trash")} Delete</button></div>`}
    </section>`;
  }
  return html + "</main>";
}

function blankDraft() {
  return { id: 0, name: "", form: "Tablet", strength: "", notation: "", meal: "after", times: [], as_needed: false,
    start_date: todayStr(), days: null, notes: "", active: true };
}

const NOTATIONS = ["1-0-1", "1-0-0", "0-0-1", "1-1-1", "OD", "BD", "TDS", "HS", "SOS"];

function screenAdd() {
  const d = state.draft;
  const sc = state.scan;
  let html = `<main>
    <button class="btn slim" data-go="meds">${icon("back")} Back</button>
    <h1 class="mt">${d.id ? "Edit medicine" : "Add a medicine"}</h1>`;
  if (!d.id) {
    html += `<div>
      <label class="btn ${sc ? "primary" : ""}">${icon("camera")} Scan prescription
        <input type="file" accept="image/*" capture="environment" id="scanfile" class="hidden"></label>
      <button class="btn ${sc ? "" : "primary"}" data-scan-off>${icon("pen")} Type it in</button>
    </div>`;
  }
  if (sc) {
    html += `<section class="card mt">
      <h2 style="margin-top:0">Prescription</h2>
      ${sc.image ? `<img src="${sc.image}" alt="Prescription photo" style="border:3px solid #000;border-radius:12px;max-height:40vh;object-fit:contain;width:100%">` : ""}
      ${sc.busy ? `<p class="big bold" aria-live="polite">Reading the prescription… ${Math.round((sc.progress || 0) * 100)}%</p>
        <div class="progress"><div style="width:${Math.round((sc.progress || 0) * 100)}%"></div></div>` : ""}
      ${sc.text !== undefined && !sc.busy ? `
        <label class="field mt"><span>Text found (you can correct it)</span><textarea id="scantext">${esc(sc.text)}</textarea></label>
        <button class="btn" data-find>Find medicines in this text</button>` : ""}
      ${sc.suggestions ? (sc.suggestions.length ? `<h3 class="mt">Choose one to fill in</h3>` + sc.suggestions.map((s, i) => `
        <div class="card dashed" style="margin:.6rem 0">
          <p class="small">“${esc(s.source_line)}”</p>
          <p class="bold">${esc(s.form)} ${esc(s.name) || "(no name)"} ${esc(s.strength)}<br>${esc(s.notation) || "timing not found"}${s.meal ? " · " + mealText(s.meal) : ""}${s.days ? ` · ${s.days} days` : ""}</p>
          <button class="btn slim" data-use="${i}">Use this</button>
        </div>`).join("") : `<div class="error">No medicine lines found. Correct the text above, or type the details below.</div>`) : ""}
    </section>`;
  }

  html += `<form id="medform" class="mt" autocomplete="off">
    <label class="field"><span>Medicine name</span><input type="text" name="name" value="${esc(d.name)}" placeholder="e.g. Metformin"></label>
    <div class="grid2">
      <label class="field"><span>Type</span><select name="form">${["Tablet", "Capsule", "Syrup", "Drops", "Injection", "Ointment"].map((f) => `<option ${d.form === f ? "selected" : ""}>${f}</option>`).join("")}</select></label>
      <label class="field"><span>Strength</span><input type="text" name="strength" value="${esc(d.strength)}" placeholder="500 mg"></label>
    </div>

    <div class="field">
      <label for="notation" class="field-title">How often (as written on the prescription)</label>
      <input type="text" id="notation" name="notation" value="${esc(d.notation)}" placeholder="1-0-1, BD, TDS…">
      <div class="chips">${NOTATIONS.map((n) => `<button type="button" class="chip" data-notation="${n}" aria-pressed="${d.notation === n}">${n}</button>`).join("")}</div>
      ${state.draftNote ? `<div class="meaning" aria-live="polite">${esc(state.draftNote)}</div>` : ""}
    </div>

    <label class="choice" style="margin-bottom:1rem"><input type="checkbox" name="as_needed" ${d.as_needed ? "checked" : ""}> Only when needed (SOS) — no reminders</label>

    ${d.as_needed ? "" : `<div class="field"><span class="field-title">Reminder times and quantity</span>
      ${d.times.map((t, i) => `<div class="timerow">
        <input type="time" data-time="${i}" value="${esc(t.time)}" aria-label="Time ${i + 1}">
        <input type="text" data-qty="${i}" value="${esc(t.qty)}" aria-label="Quantity ${i + 1}">
        <button type="button" class="iconbtn" data-rmtime="${i}" aria-label="Remove time ${i + 1}">${icon("x")}</button></div>`).join("")}
      <button type="button" class="btn slim" data-addtime>${icon("plus")} Add a time</button>
    </div>`}

    <div class="field"><span class="field-title">Food</span>
      <div class="choices">${[["before", "Before food"], ["after", "After food"], ["with", "With food"], ["", "Doesn't matter"]].map(([v, l]) =>
        `<label class="choice"><input type="radio" name="meal" value="${v}" ${d.meal === v ? "checked" : ""}> ${l}</label>`).join("")}</div>
    </div>

    <div>
      <label class="field"><span>Start date</span><input type="date" name="start_date" value="${esc(d.start_date)}"></label>
      <label class="field"><span>Days</span><input type="number" name="days" min="1" inputmode="numeric" value="${d.days ?? ""}" placeholder="Ongoing"></label>
    </div>
    <p class="hint" style="margin-top:-.6rem;margin-bottom:1rem">Leave Days empty if it is ongoing.</p>
    <label class="field"><span>Notes (optional)</span><input type="text" name="notes" value="${esc(d.notes)}" placeholder="e.g. with warm water"></label>

    <label class="confirm"><input type="checkbox" id="confirmed" ${state.draftConfirmed ? "checked" : ""}>
      <span>I have checked the name, dose and timings against the prescription.</span></label>
    ${state.error ? `<div class="error" role="alert">${esc(state.error)}</div>` : ""}
    <button class="btn primary" type="submit" ${state.draftConfirmed ? "" : "disabled"}>${icon("check")} Save and turn on reminders</button>
    <p class="small center mt">MediCare only reminds. Follow your doctor's instructions.</p>
  </form></main>`;
  return html;
}

function screenHistory() {
  const ev = state.history;
  const final = ev.filter((e) => ["taken", "missed", "unconfirmed"].includes(e.action));
  const count = (a) => final.filter((e) => e.action === a).length;
  let html = `<main>${previewNote()}<h1>History</h1><p>Last 7 days</p>
    <div class="stat"><div><b>${count("taken")}</b>Taken</div><div><b>${count("missed")}</b>Skipped</div><div><b>${count("unconfirmed")}</b>Not confirmed</div></div>`;
  if (state.today?.misses_in_row) html += `<p class="big bold mt">${state.today.misses_in_row} missed in a row right now.</p>`;
  if (!ev.length) return html + `<section class="card dashed mt"><p>No records yet. Every answer to a reminder is saved here with the time.</p></section></main>`;
  const words = { taken: "Taken", missed: "Skipped", unconfirmed: "Not confirmed", postponed: "Later" };
  let lastDay = "";
  for (const e of ev) {
    const day = e.at.slice(0, 10);
    if (day !== lastDay) {
      if (lastDay) html += `</section>`;
      html += `<h2 class="history-day">${dayLabel(day)}</h2><section class="card">`;
      lastDay = day;
    }
    html += `<div class="event"><div class="bold">${dtTime(e.at)}</div>
      <div><span class="tag ${e.action === "postponed" ? "postponed" : e.action}">${words[e.action] || e.action}</span>
      <div class="bold">${esc(e.name)}</div><div class="small">${esc(e.qty)} ${unitFor(e.form, e.qty)} · due ${dayLabel(e.scheduled.slice(0, 10)).toLowerCase() === "today" ? "" : dayLabel(e.scheduled.slice(0, 10)) + " "}${time12(e.scheduled.slice(11))}</div></div></div>`;
  }
  return html + `</section></main>`;
}

function screenSettings() {
  const s = state.settings;
  let xl = false;
  try { xl = localStorage.getItem("medicare-text") === "xl"; } catch { /* ignore */ }
  return `<main>${previewNote()}<h1>Settings</h1>
    <form id="settingsform">
      <h2>Text size</h2>
      <div class="choices">
        <label class="choice"><input type="radio" name="textsize" value="l" ${xl ? "" : "checked"}> Large</label>
        <label class="choice"><input type="radio" name="textsize" value="xl" ${xl ? "checked" : ""}> Extra large</label>
      </div>
      <h2>You</h2>
      <label class="field"><span>Your name</span><input type="text" name="user_name" value="${esc(s.user_name)}"></label>
      <h2>Caregiver</h2>
      <label class="field"><span>Caregiver's name</span><input type="text" name="caregiver_name" value="${esc(s.caregiver_name)}"></label>
      <label class="field"><span>Caregiver's mobile number</span><input type="tel" name="caregiver_phone" value="${esc(s.caregiver_phone)}" inputmode="tel"></label>
      <label class="field"><span>Tell caregiver after this many misses in a row</span><input type="number" name="miss_threshold" min="1" max="10" value="${s.miss_threshold}"></label>
      <label class="choice"><input type="checkbox" name="auto_sms" ${s.auto_sms ? "checked" : ""}> Send an SMS to the caregiver automatically</label>
      <p class="hint" style="margin:.4rem 0 1rem">The phone texts the caregiver by itself, even if MediCare is closed. Uses your normal SMS rate. Android phones only.</p>
      ${s.auto_sms ? `<button type="button" class="btn" data-smstest>${icon("phone")} Send a test SMS</button>` : ""}
      <h2>Reminders</h2>
      <label class="field"><span>Wait this many minutes for an answer (grace period)</span><input type="number" name="grace_minutes" min="5" max="240" value="${s.grace_minutes}"></label>
      <label class="field"><span>"Later" waits this many minutes</span><input type="number" name="snooze_minutes" min="1" max="120" value="${s.snooze_minutes}"></label>
      <label class="choice" style="margin-bottom:1rem"><input type="checkbox" name="voice" ${s.voice ? "checked" : ""}> Speak reminders aloud</label>
      <h2>Usual times</h2>
      ${timeFields(s)}
      ${state.error ? `<div class="error" role="alert">${esc(state.error)}</div>` : ""}
      <button class="btn primary" type="submit">${icon("check")} Save settings</button>
    </form>
    <h2>Check reminders</h2>
    <button class="btn" data-perm>${icon("bell")} Allow notifications</button>
    <button class="btn" data-test>${icon("speaker")} Try a reminder now</button>
    <h2>About</h2>
    <section class="card"><p class="bold">MediCare: Smart Medicine Reminder</p>
      <p>Community Project (1BCP308), Department of Information Science &amp; Engineering, DSCE Bengaluru.</p>
      <p>Monish R · Prajwal KS · Prarabha Bharadwaj · Preetham PM<br>Guide: Dr. Chandrakala B M</p>
      <p class="small">MediCare is a reminder and tracking aid. It does not diagnose, prescribe or change a doctor's instructions. All data stays on this device.</p></section>
  </main>`;
}

function overlayHtml() {
  const ds = state.overlay;
  return `<div class="overlay" role="alertdialog" aria-modal="true" aria-labelledby="ov-title"><div class="inner">
    <h1 id="ov-title">${icon("bell")} Time for your medicine</h1>
    ${ds.map((d) => `<div style="border-top:4px solid #fff;padding-top:1rem;margin-top:1rem">
      <div class="med">${esc(d.name)} ${esc(d.strength)}</div>
      <p class="big">${esc(d.qty)} ${unitFor(d.form, d.qty)}${d.meal ? " · " + mealText(d.meal) : ""}</p>
      ${d.id > 0 ? `
      <button class="btn" data-respond="taken" data-id="${d.id}">${icon("check")} I took it</button>
      <div class="grid2"><button class="btn outline" data-respond="postpone" data-id="${d.id}">${icon("clock")} Later</button>
      <button class="btn outline" data-respond="missed" data-id="${d.id}">${icon("x")} Skipped</button></div>` : ""}
    </div>`).join("")}
    <button class="btn outline mt" data-close-overlay>${ds.some((d) => d.id > 0) ? "Close (answer later)" : "Close"}</button>
  </div></div>`;
}

// ---------------- render ----------------
function render() {
  const screens = { onboarding: screenOnboarding, home: screenHome, meds: screenMeds, add: screenAdd, history: screenHistory, settings: screenSettings };
  if (state.screen === "loading") { app.innerHTML = `<main><p class="big">Loading…</p></main>`; return; }
  const withNav = state.screen !== "onboarding";
  app.innerHTML = topbar() + (screens[state.screen]?.() || "") + (withNav ? tabs() : "") + (state.overlay ? overlayHtml() : "");
}

// ---------------- medicine form ----------------
function readMedForm() {
  const f = document.getElementById("medform");
  if (!f) return;
  const d = state.draft;
  const v = (n) => f.elements[n]?.value ?? "";
  d.name = v("name"); d.form = v("form"); d.strength = v("strength"); d.notation = v("notation");
  d.as_needed = f.elements.as_needed.checked;
  d.meal = f.querySelector("input[name=meal]:checked")?.value ?? "";
  d.start_date = v("start_date");
  d.days = v("days") ? Number(v("days")) : null;
  d.notes = v("notes");
  f.querySelectorAll("[data-time]").forEach((el) => { d.times[+el.dataset.time].time = el.value; });
  f.querySelectorAll("[data-qty]").forEach((el) => { d.times[+el.dataset.qty].qty = el.value; });
}

async function applyNotation(text, { keepMeal = false } = {}) {
  const d = state.draft;
  d.notation = text;
  state.draftConfirmed = false;
  if (!text.trim()) { state.draftNote = ""; return; }
  const r = await api.parseNotation(text);
  if (!r.recognised) { state.draftNote = "Not recognised. Set the times below yourself."; return; }
  d.as_needed = r.as_needed;
  d.times = r.times;
  if (r.meal && !keepMeal) d.meal = r.meal;
  state.draftNote = `Means: ${r.meaning}. Times set below — please check them.`;
}

async function startScan(file) {
  state.scan = { image: URL.createObjectURL(file), busy: true, progress: 0 };
  render();
  try {
    const { readPrescription } = await import("./ocr.js");
    const text = await readPrescription(file, (m) => {
      if (m.status === "recognizing text") {
        state.scan.progress = m.progress;
        const bar = document.querySelector(".progress > div");
        if (bar) { bar.style.width = `${Math.round(m.progress * 100)}%`; bar.parentElement.previousElementSibling.textContent = `Reading the prescription… ${Math.round(m.progress * 100)}%`; }
      }
    });
    state.scan.busy = false;
    state.scan.text = text;
    state.scan.suggestions = await api.parsePrescription(text);
  } catch (e) {
    state.scan.busy = false;
    state.scan.text = "";
    state.error = "Could not read the photo: " + errText(e) + ". Please type the details in.";
  }
  render();
}

// ---------------- events ----------------
document.addEventListener("click", async (ev) => {
  const el = ev.target.closest("button, [data-go]");
  if (!el) return;
  const ds = el.dataset;
  try {
    if (ds.go) {
      if (ds.go === "add") { state.draft = blankDraft(); state.draftConfirmed = false; state.draftNote = ""; state.scan = null; }
      return go(ds.go);
    }
    if (ds.respond) {
      await api.respond(Number(ds.id), ds.respond);
      window.speechSynthesis?.cancel();
      if (state.overlay) {
        state.overlay = state.overlay.filter((d) => d.id !== Number(ds.id));
        if (!state.overlay.length) state.overlay = null;
      }
      toast({ taken: "Recorded: taken", postpone: `I will remind you again in ${state.settings.snooze_minutes} minutes`, missed: "Recorded: skipped" }[ds.respond]);
      await loadToday();
      if (state.screen === "history") state.history = await api.history(7);
      return render();
    }
    if ("closeOverlay" in ds) { state.overlay = null; window.speechSynthesis?.cancel(); return render(); }
    if (ds.alert) {
      const a = state.today.alert;
      if (ds.alert === "dismiss") { await api.closeAlert(a.id, "dismissed"); await loadToday(); return render(); }
      if (!navigator.onLine && ds.alert === "whatsapp") { toast("No internet right now. Try SMS, or try again later."); return; }
      const phone = state.settings.caregiver_phone.replace(/[^\d+]/g, "");
      let url;
      if (ds.alert === "sms") url = `sms:${phone}?body=${encodeURIComponent(a.message)}`;
      else { const digits = phone.replace(/\D/g, ""); url = `https://wa.me/${digits.length === 10 ? "91" + digits : digits}?text=${encodeURIComponent(a.message)}`; }
      if (inTauri) { const { openUrl } = await import("@tauri-apps/plugin-opener"); await openUrl(url); }
      else window.open(url, "_blank");
      await api.closeAlert(a.id, "sent");
      await loadToday();
      toast("Message opened. Press send in the messaging app.");
      return render();
    }
    if (ds.edit) {
      const m = state.meds.find((m) => m.id === Number(ds.edit));
      state.draft = JSON.parse(JSON.stringify(m)); state.draftConfirmed = false; state.draftNote = ""; state.scan = null;
      return go("add");
    }
    if (ds.del) { state.confirmDelete = Number(ds.del); return render(); }
    if ("delNo" in ds) { state.confirmDelete = null; return render(); }
    if (ds.delYes) {
      await api.deleteMedicine(Number(ds.delYes));
      toast("Deleted");
      return go("meds");
    }
    if (ds.notation) { readMedForm(); await applyNotation(ds.notation); return render(); }
    if ("addtime" in ds) { readMedForm(); state.draft.times.push({ time: state.settings.morning, qty: "1" }); state.draftConfirmed = false; return render(); }
    if (ds.rmtime) { readMedForm(); state.draft.times.splice(Number(ds.rmtime), 1); state.draftConfirmed = false; return render(); }
    if ("scanOff" in ds) { readMedForm(); state.scan = null; return render(); }
    if ("find" in ds) {
      state.scan.text = document.getElementById("scantext").value;
      state.scan.suggestions = await api.parsePrescription(state.scan.text);
      return render();
    }
    if (ds.use) {
      readMedForm();
      const s = state.scan.suggestions[Number(ds.use)];
      Object.assign(state.draft, { name: s.name, form: s.form, strength: s.strength, days: s.days ?? null, meal: s.meal || state.draft.meal });
      if (s.notation) await applyNotation(s.notation, { keepMeal: !!s.meal });
      if (s.meal) state.draft.meal = s.meal;
      state.draftConfirmed = false;
      render();
      document.querySelector("input[name=name]")?.scrollIntoView({ behavior: "smooth", block: "center" });
      return toast("Filled in. Please check every detail.");
    }
    if ("smstest" in ds) {
      await api.smsTest();
      toast(`Test SMS sent to ${state.settings.caregiver_name || "the caregiver"}`);
      return;
    }
    if ("perm" in ds) { toast((await ensurePermission()) ? "Notifications are allowed" : "Notifications are not allowed. Turn them on in the phone's settings."); return; }
    if ("test" in ds) {
      openReminder([{ id: -1, name: "Test medicine", strength: "", qty: "1", form: "Tablet", meal: "after", due_at: "" }]);
      return;
    }
  } catch (e) {
    state.error = errText(e);
    render();
  }
});

document.addEventListener("change", async (ev) => {
  const t = ev.target;
  if (t.id === "scanfile" && t.files?.[0]) { readMedForm(); state.error = ""; return startScan(t.files[0]); }
  if (t.id === "confirmed") {
    state.draftConfirmed = t.checked;
    const btn = document.querySelector("#medform button[type=submit]");
    if (btn) btn.disabled = !t.checked;
    return;
  }
  if (t.closest("#medform")) {
    readMedForm();
    if (t.name === "notation") { await applyNotation(t.value); return render(); }
    if (t.name === "as_needed") { state.draftConfirmed = false; return render(); }
    // Any change to the details means they must be checked again.
    if (state.draftConfirmed) { state.draftConfirmed = false; render(); }
  }
  if (t.name === "textsize") {
    try { localStorage.setItem("medicare-text", t.value); } catch { /* ignore */ }
    applyTextSize();
  }
});

document.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  state.error = "";
  try {
    if (f.id === "onboard" || f.id === "settingsform") {
      const v = (n) => f.elements[n]?.value ?? "";
      const s = { ...state.settings };
      for (const k of ["user_name", "caregiver_name", "caregiver_phone", "morning", "afternoon", "evening", "night"]) s[k] = v(k).trim();
      if (f.id === "settingsform") {
        s.miss_threshold = Number(v("miss_threshold"));
        s.grace_minutes = Number(v("grace_minutes"));
        s.snooze_minutes = Math.max(1, Number(v("snooze_minutes")) || 10);
        s.voice = f.elements.voice.checked;
        s.auto_sms = f.elements.auto_sms.checked;
        if (s.auto_sms && !state.settings.auto_sms) {
          if (!s.caregiver_phone) throw "Add the caregiver's mobile number to send automatic SMS";
          const st = await api.smsStatus(true);
          if (st.supported && st.permission !== "granted") {
            s.auto_sms = false;
            state.error = "SMS permission was not given, so automatic SMS is off. You can allow it in the phone's Settings > Apps > MediCare > Permissions.";
          } else if (!st.supported) {
            toast("Automatic SMS works only in the Android app");
          }
        }
      }
      if (!s.user_name) throw "Please enter your name";
      s.onboarded = true;
      state.settings = await api.saveSettings(s);
      if (f.id === "onboard") { await ensurePermission().catch(() => {}); return go("home"); }
      if (!state.error) toast("Settings saved");
      return render();
    }
    if (f.id === "medform") {
      readMedForm();
      await api.saveMedicine(state.draft, state.draftConfirmed);
      toast("Saved. Reminders are on.");
      state.draft = null;
      return go("meds");
    }
  } catch (e) {
    state.error = errText(e);
    render();
    document.querySelector(".error")?.scrollIntoView({ block: "center" });
  }
});

// ---------------- start ----------------
async function start() {
  applyTextSize();
  try {
    state.settings = await api.getSettings();
  } catch (e) {
    app.innerHTML = `<main><div class="error">Could not open the database: ${esc(errText(e))}</div></main>`;
    return;
  }
  if (!state.settings.onboarded) { state.screen = "onboarding"; render(); }
  else await go("home");

  // Check for due reminders every 20 seconds, and refresh the clock.
  setInterval(async () => {
    const c = document.getElementById("clock");
    const n = new Date();
    if (c) c.textContent = time12(`${pad(n.getHours())}:${pad(n.getMinutes())}`);
    if (state.screen === "onboarding") return;
    try {
      const before = JSON.stringify(state.today);
      await loadToday();
      const typing = document.activeElement && ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement.tagName);
      if (state.screen === "home" && !typing && JSON.stringify(state.today) !== before) render();
    } catch { /* try again next time */ }
  }, 20000);
  document.addEventListener("visibilitychange", () => { if (!document.hidden && state.screen === "home") go("home"); });
}
start();
