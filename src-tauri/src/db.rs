//! Local SQLite storage and dose-state rules.
//!
//! Every function takes `now` explicitly so the rules can be tested with a
//! fixed clock. The Tauri commands pass the device's local time.

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::schedule::{parse_notation, Slot};

const FMT: &str = "%Y-%m-%d %H:%M:%S";

pub type Res<T> = Result<T, String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub onboarded: bool,
    pub user_name: String,
    pub caregiver_name: String,
    pub caregiver_phone: String,
    /// Minutes a reminder stays open before it counts as unconfirmed.
    pub grace_minutes: i64,
    /// Missed or unconfirmed doses in a row before the caregiver is alerted.
    pub miss_threshold: i64,
    pub snooze_minutes: i64,
    pub voice: bool,
    /// Send the caregiver alert by SMS automatically (Android only).
    pub auto_sms: bool,
    pub morning: String,
    pub afternoon: String,
    pub evening: String,
    pub night: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            onboarded: false,
            user_name: String::new(),
            caregiver_name: String::new(),
            caregiver_phone: String::new(),
            grace_minutes: 30,
            miss_threshold: 2,
            snooze_minutes: 10,
            voice: true,
            auto_sms: false,
            morning: "08:00".into(),
            afternoon: "13:00".into(),
            evening: "18:00".into(),
            night: "21:00".into(),
        }
    }
}

impl Settings {
    pub fn time_for(&self, slot: Slot) -> String {
        match slot {
            Slot::Morning => self.morning.clone(),
            Slot::Afternoon => self.afternoon.clone(),
            Slot::Evening => self.evening.clone(),
            Slot::Night => self.night.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MedTime {
    /// "HH:MM", 24-hour.
    pub time: String,
    pub qty: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Medicine {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub form: String,
    pub strength: String,
    pub notation: String,
    /// "before", "after", "with" or "".
    pub meal: String,
    pub times: Vec<MedTime>,
    pub as_needed: bool,
    /// "YYYY-MM-DD"
    pub start_date: String,
    /// Number of days to take it; None means ongoing.
    pub days: Option<i64>,
    pub notes: String,
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct DoseView {
    pub id: i64,
    pub medicine_id: i64,
    pub name: String,
    pub form: String,
    pub strength: String,
    pub meal: String,
    pub qty: String,
    pub date: String,
    /// Original scheduled time "HH:MM".
    pub time: String,
    /// When it is due now (moves forward when postponed), "YYYY-MM-DD HH:MM:SS".
    pub due_at: String,
    /// Stored outcome: pending, postponed, taken, missed, unconfirmed.
    pub status: String,
    /// What the screen should show: upcoming, due, postponed, taken, missed, unconfirmed.
    pub state: String,
    pub responded_at: Option<String>,
    pub postpone_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Alert {
    pub id: i64,
    pub created_at: String,
    pub miss_count: i64,
    pub message: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Today {
    pub now: String,
    pub doses: Vec<DoseView>,
    /// Doses that need an answer right now (inside the grace period).
    pub due: Vec<DoseView>,
    pub next: Option<DoseView>,
    pub misses_in_row: i64,
    pub alert: Option<Alert>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlannedSms {
    pub id: i64,
    /// Local time "YYYY-MM-DD HH:MM:SS"
    pub at: String,
    pub phone: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEvent {
    pub at: String,
    pub action: String,
    pub name: String,
    pub qty: String,
    pub form: String,
    pub scheduled: String,
}

pub struct Db {
    conn: Connection,
}

fn fmt(dt: NaiveDateTime) -> String {
    dt.format(FMT).to_string()
}

fn parse_dt(s: &str) -> Res<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, FMT).map_err(e)
}

pub fn parse_hm(s: &str) -> Res<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M").map_err(|_| format!("'{s}' is not a time like 08:30"))
}

impl Db {
    pub fn open(path: &std::path::Path) -> Res<Db> {
        let conn = Connection::open(path).map_err(e)?;
        Db::init(conn)
    }

    pub fn memory() -> Res<Db> {
        Db::init(Connection::open_in_memory().map_err(e)?)
    }

    fn init(conn: Connection) -> Res<Db> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS medicines (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL, form TEXT NOT NULL, strength TEXT NOT NULL,
                notation TEXT NOT NULL, meal TEXT NOT NULL, times TEXT NOT NULL,
                as_needed INTEGER NOT NULL, start_date TEXT NOT NULL, days INTEGER,
                notes TEXT NOT NULL, active INTEGER NOT NULL, verified_at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS doses (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                medicine_id INTEGER NOT NULL REFERENCES medicines(id) ON DELETE CASCADE,
                date TEXT NOT NULL, time TEXT NOT NULL, qty TEXT NOT NULL,
                due_at TEXT NOT NULL, status TEXT NOT NULL,
                responded_at TEXT, postpone_count INTEGER NOT NULL DEFAULT 0,
                UNIQUE(medicine_id, date, time));
             CREATE TABLE IF NOT EXISTS dose_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                dose_id INTEGER NOT NULL REFERENCES doses(id) ON DELETE CASCADE,
                action TEXT NOT NULL, at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS alerts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at TEXT NOT NULL, miss_count INTEGER NOT NULL,
                message TEXT NOT NULL, status TEXT NOT NULL, handled_at TEXT);",
        )
        .map_err(e)?;
        Ok(Db { conn })
    }

    // ---------- settings ----------

    pub fn settings(&self) -> Res<Settings> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key='app'", [], |r| r.get(0))
            .optional()
            .map_err(e)?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    pub fn save_settings(&self, s: &Settings) -> Res<Settings> {
        for t in [&s.morning, &s.afternoon, &s.evening, &s.night] {
            parse_hm(t)?;
        }
        if s.grace_minutes < 5 || s.grace_minutes > 240 {
            return Err("Grace period must be between 5 and 240 minutes".into());
        }
        if s.miss_threshold < 1 || s.miss_threshold > 10 {
            return Err("Alert threshold must be between 1 and 10".into());
        }
        let json = serde_json::to_string(s).map_err(e)?;
        self.conn
            .execute(
                "INSERT INTO settings(key,value) VALUES('app',?1)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [json],
            )
            .map_err(e)?;
        Ok(s.clone())
    }

    fn meta(&self, key: &str) -> Res<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .map_err(e)
    }

    fn set_meta(&self, key: &str, value: &str) -> Res<()> {
        self.conn
            .execute(
                "INSERT INTO settings(key,value) VALUES(?1,?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [key, value],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Convert a notation into concrete clock times using the user's settings.
    pub fn times_for_notation(&self, notation: &str) -> Res<(crate::schedule::NotationResult, Vec<MedTime>)> {
        let s = self.settings()?;
        let r = parse_notation(notation);
        let times = r
            .slots
            .iter()
            .map(|sd| MedTime { time: s.time_for(sd.slot), qty: sd.qty.clone() })
            .collect();
        Ok((r, times))
    }

    // ---------- medicines ----------

    fn validate(m: &Medicine) -> Res<()> {
        if m.name.trim().is_empty() {
            return Err("Please enter the medicine name".into());
        }
        NaiveDate::parse_from_str(&m.start_date, "%Y-%m-%d").map_err(|_| "Start date is not valid".to_string())?;
        if !m.as_needed && m.times.is_empty() {
            return Err("Add at least one time, or mark it as 'only when needed'".into());
        }
        for t in &m.times {
            parse_hm(&t.time)?;
            if t.qty.trim().is_empty() {
                return Err("Each time needs a quantity".into());
            }
        }
        if let Some(d) = m.days {
            if d < 1 {
                return Err("Number of days must be 1 or more".into());
            }
        }
        Ok(())
    }

    /// The verification gate: nothing is scheduled unless the user confirmed.
    pub fn save_medicine(&self, m: &Medicine, confirmed: bool, now: NaiveDateTime) -> Res<i64> {
        if !confirmed {
            return Err("Please check the details and tick 'I have checked' before saving".into());
        }
        Db::validate(m)?;
        let times = serde_json::to_string(&m.times).map_err(e)?;
        let id = if m.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO medicines(name,form,strength,notation,meal,times,as_needed,start_date,days,notes,active,verified_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                    params![
                        m.name.trim(), m.form, m.strength.trim(), m.notation.trim(), m.meal, times,
                        m.as_needed, m.start_date, m.days, m.notes.trim(), m.active, fmt(now)
                    ],
                )
                .map_err(e)?;
            self.conn.last_insert_rowid()
        } else {
            self.conn
                .execute(
                    "UPDATE medicines SET name=?1,form=?2,strength=?3,notation=?4,meal=?5,times=?6,as_needed=?7,
                     start_date=?8,days=?9,notes=?10,active=?11,verified_at=?12 WHERE id=?13",
                    params![
                        m.name.trim(), m.form, m.strength.trim(), m.notation.trim(), m.meal, times,
                        m.as_needed, m.start_date, m.days, m.notes.trim(), m.active, fmt(now), m.id
                    ],
                )
                .map_err(e)?;
            // Drop doses that have not happened yet; they are rebuilt from the new schedule.
            self.conn
                .execute(
                    "DELETE FROM doses WHERE medicine_id=?1 AND status IN ('pending','postponed') AND due_at > ?2",
                    params![m.id, fmt(now)],
                )
                .map_err(e)?;
            m.id
        };
        self.generate(now)?;
        Ok(id)
    }

    pub fn delete_medicine(&self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM medicines WHERE id=?1", [id]).map_err(e)?;
        Ok(())
    }

    pub fn medicines(&self) -> Res<Vec<Medicine>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT id,name,form,strength,notation,meal,times,as_needed,start_date,days,notes,active
                 FROM medicines ORDER BY active DESC, name COLLATE NOCASE",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                let times: String = r.get(6)?;
                Ok(Medicine {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    form: r.get(2)?,
                    strength: r.get(3)?,
                    notation: r.get(4)?,
                    meal: r.get(5)?,
                    times: serde_json::from_str(&times).unwrap_or_default(),
                    as_needed: r.get(7)?,
                    start_date: r.get(8)?,
                    days: r.get(9)?,
                    notes: r.get(10)?,
                    active: r.get(11)?,
                })
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    // ---------- dose generation and state ----------

    /// Create dose rows for every day from the last generated day up to today
    /// (at most 7 days back), so days when the app was closed still count.
    fn generate(&self, now: NaiveDateTime) -> Res<()> {
        let today = now.date();
        let from = self
            .meta("generated_through")?
            .and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
            .map(|d| d.max(today - Duration::days(7)))
            .unwrap_or(today)
            .min(today);
        let meds = self.medicines()?;
        // Also build tomorrow, so tonight's notifications can cover the morning.
        let last = today + Duration::days(1);
        let mut day = from;
        while day <= last {
            for m in meds.iter().filter(|m| m.active && !m.as_needed) {
                let start = NaiveDate::parse_from_str(&m.start_date, "%Y-%m-%d").map_err(e)?;
                if day < start {
                    continue;
                }
                if let Some(n) = m.days {
                    if day >= start + Duration::days(n) {
                        continue;
                    }
                }
                for t in &m.times {
                    let due = day.and_time(parse_hm(&t.time)?);
                    // A medicine added at 14:00 should not create a "missed" 08:00 dose today.
                    let verified: String = self
                        .conn
                        .query_row("SELECT verified_at FROM medicines WHERE id=?1", [m.id], |r| r.get(0))
                        .map_err(e)?;
                    if due < parse_dt(&verified)? {
                        continue;
                    }
                    self.conn
                        .execute(
                            "INSERT OR IGNORE INTO doses(medicine_id,date,time,qty,due_at,status)
                             VALUES(?1,?2,?3,?4,?5,'pending')",
                            params![m.id, day.to_string(), t.time, t.qty, fmt(due)],
                        )
                        .map_err(e)?;
                }
            }
            day += Duration::days(1);
        }
        self.set_meta("generated_through", &last.to_string())
    }

    fn event(&self, dose_id: i64, action: &str, at: NaiveDateTime) -> Res<()> {
        self.conn
            .execute(
                "INSERT INTO dose_events(dose_id,action,at) VALUES(?1,?2,?3)",
                params![dose_id, action, fmt(at)],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Bring everything up to date: create today's doses, mark reminders whose
    /// grace period ran out as unconfirmed, and raise a caregiver alert when
    /// the repeated-miss threshold is reached.
    pub fn refresh(&self, now: NaiveDateTime) -> Res<()> {
        self.generate(now)?;
        let s = self.settings()?;
        let cutoff = now - Duration::minutes(s.grace_minutes);
        let expired: Vec<i64> = {
            let mut st = self
                .conn
                .prepare("SELECT id FROM doses WHERE status IN ('pending','postponed') AND due_at <= ?1")
                .map_err(e)?;
            let ids = st.query_map([fmt(cutoff)], |r| r.get(0)).map_err(e)?;
            ids.collect::<Result<Vec<_>, _>>().map_err(e)?
        };
        for id in expired {
            self.conn
                .execute("UPDATE doses SET status='unconfirmed' WHERE id=?1", [id])
                .map_err(e)?;
            self.event(id, "unconfirmed", now)?;
        }
        self.check_alert(now, &s)
    }

    /// Missed or unconfirmed doses in a row, most recent first, since the last
    /// taken dose or the last time the caregiver was told.
    pub fn misses_in_row(&self) -> Res<(i64, Option<String>)> {
        let reset = self.meta("alert_reset_at")?.unwrap_or_else(|| "0000".into());
        let mut st = self
            .conn
            .prepare(
                "SELECT d.status, m.name, d.time FROM doses d JOIN medicines m ON m.id=d.medicine_id
                 WHERE d.status IN ('taken','missed','unconfirmed') AND d.due_at > ?1
                 ORDER BY d.due_at DESC, d.id DESC",
            )
            .map_err(e)?;
        let rows = st
            .query_map([reset], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(e)?;
        let mut count = 0;
        let mut last = None;
        for row in rows {
            let (status, name, time) = row.map_err(e)?;
            if status == "taken" {
                break;
            }
            if last.is_none() {
                last = Some(format!("{name} at {time}"));
            }
            count += 1;
        }
        Ok((count, last))
    }

    fn alert_message(s: &Settings, count: i64, last: &str) -> String {
        let who = if s.user_name.trim().is_empty() { "Your family member".to_string() } else { s.user_name.trim().to_string() };
        format!(
            "MediCare alert: {who} has missed or not confirmed {count} medicine reminders in a row. Most recent: {last}. Please check on them."
        )
    }

    fn check_alert(&self, now: NaiveDateTime, s: &Settings) -> Res<()> {
        if self.open_alert()?.is_some() {
            return Ok(());
        }
        let (count, last) = self.misses_in_row()?;
        if count >= s.miss_threshold {
            let message = Db::alert_message(s, count, &last.unwrap_or_default());
            self.conn
                .execute(
                    "INSERT INTO alerts(created_at,miss_count,message,status) VALUES(?1,?2,?3,'open')",
                    params![fmt(now), count, message],
                )
                .map_err(e)?;
        }
        Ok(())
    }

    pub fn open_alert(&self) -> Res<Option<Alert>> {
        self.conn
            .query_row(
                "SELECT id,created_at,miss_count,message,status FROM alerts WHERE status='open' ORDER BY id DESC LIMIT 1",
                [],
                |r| {
                    Ok(Alert {
                        id: r.get(0)?,
                        created_at: r.get(1)?,
                        miss_count: r.get(2)?,
                        message: r.get(3)?,
                        status: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(e)
    }

    /// status: "sent" (caregiver was messaged) or "dismissed". Either way the
    /// miss counter starts again from now.
    pub fn close_alert(&self, id: i64, status: &str, now: NaiveDateTime) -> Res<()> {
        if status != "sent" && status != "dismissed" {
            return Err("Unknown alert status".into());
        }
        self.conn
            .execute(
                "UPDATE alerts SET status=?1, handled_at=?2 WHERE id=?3",
                params![status, fmt(now), id],
            )
            .map_err(e)?;
        self.set_meta("alert_reset_at", &fmt(now))
    }

    /// For automatic SMS: if the reminders still waiting go unanswered, when
    /// would the miss threshold be reached? Returns at most one planned SMS,
    /// for the dose whose grace period ending would trigger the alert.
    /// The phone sends it at that time unless the plan is replaced first
    /// (every answer in the app replans).
    pub fn planned_sms(&self, now: NaiveDateTime) -> Res<Option<PlannedSms>> {
        let s = self.settings()?;
        if !s.auto_sms || s.caregiver_phone.trim().is_empty() || self.open_alert()?.is_some() {
            return Ok(None);
        }
        let (mut count, _) = self.misses_in_row()?;
        let waiting = self.doses_where(
            "d.status IN ('pending','postponed') AND d.due_at > ?1",
            &fmt(now - Duration::minutes(s.grace_minutes)),
            now,
            s.grace_minutes,
        )?;
        let mut waiting = waiting;
        waiting.sort_by(|a, b| a.due_at.cmp(&b.due_at).then(a.id.cmp(&b.id)));
        for d in waiting {
            count += 1;
            if count >= s.miss_threshold {
                let at = parse_dt(&d.due_at)? + Duration::minutes(s.grace_minutes) + Duration::minutes(1);
                return Ok(Some(PlannedSms {
                    id: d.id,
                    at: fmt(at),
                    phone: s.caregiver_phone.trim().to_string(),
                    message: Db::alert_message(&s, count, &format!("{} at {}", d.name, d.time)),
                }));
            }
        }
        Ok(None)
    }

    /// The phone already texted the caregiver (while the app was closed):
    /// close the open alert as sent, so it is not sent twice.
    pub fn mark_alert_sent_by_phone(&self, at: NaiveDateTime) -> Res<()> {
        if let Some(a) = self.open_alert()? {
            self.close_alert(a.id, "sent", at)?;
        } else {
            self.set_meta("alert_reset_at", &fmt(at))?;
        }
        Ok(())
    }

    pub fn respond(&self, dose_id: i64, action: &str, now: NaiveDateTime) -> Res<()> {
        let s = self.settings()?;
        match action {
            "taken" | "missed" => {
                self.conn
                    .execute(
                        "UPDATE doses SET status=?1, responded_at=?2 WHERE id=?3",
                        params![action, fmt(now), dose_id],
                    )
                    .map_err(e)?;
            }
            "postpone" => {
                let due = now + Duration::minutes(s.snooze_minutes);
                self.conn
                    .execute(
                        "UPDATE doses SET status='postponed', due_at=?1, responded_at=?2,
                         postpone_count=postpone_count+1 WHERE id=?3",
                        params![fmt(due), fmt(now), dose_id],
                    )
                    .map_err(e)?;
            }
            _ => return Err(format!("Unknown action '{action}'")),
        }
        self.event(dose_id, if action == "postpone" { "postponed" } else { action }, now)?;
        self.refresh(now)
    }

    fn doses_where(&self, clause: &str, arg: &str, now: NaiveDateTime, grace: i64) -> Res<Vec<DoseView>> {
        let sql = format!(
            "SELECT d.id,d.medicine_id,m.name,m.form,m.strength,m.meal,d.qty,d.date,d.time,d.due_at,d.status,
                    d.responded_at,d.postpone_count
             FROM doses d JOIN medicines m ON m.id=d.medicine_id WHERE {clause}
             ORDER BY d.time, m.name COLLATE NOCASE"
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map([arg], |r| {
                Ok(DoseView {
                    id: r.get(0)?,
                    medicine_id: r.get(1)?,
                    name: r.get(2)?,
                    form: r.get(3)?,
                    strength: r.get(4)?,
                    meal: r.get(5)?,
                    qty: r.get(6)?,
                    date: r.get(7)?,
                    time: r.get(8)?,
                    due_at: r.get(9)?,
                    status: r.get(10)?,
                    state: String::new(),
                    responded_at: r.get(11)?,
                    postpone_count: r.get(12)?,
                })
            })
            .map_err(e)?;
        let mut out = rows.collect::<Result<Vec<_>, _>>().map_err(e)?;
        for d in out.iter_mut() {
            d.state = match d.status.as_str() {
                "pending" | "postponed" => {
                    let due = parse_dt(&d.due_at)?;
                    if now < due {
                        if d.status == "postponed" { "postponed" } else { "upcoming" }
                    } else if now < due + Duration::minutes(grace) {
                        "due"
                    } else {
                        "unconfirmed"
                    }
                }
                other => other,
            }
            .to_string();
        }
        Ok(out)
    }

    pub fn today(&self, now: NaiveDateTime) -> Res<Today> {
        self.refresh(now)?;
        let s = self.settings()?;
        let doses = self.doses_where("d.date = ?1", &now.date().to_string(), now, s.grace_minutes)?;
        // Reminders still inside their grace period, including late ones from yesterday.
        let mut due = self.doses_where("d.status IN ('pending','postponed') AND d.due_at <= ?1", &fmt(now), now, s.grace_minutes)?;
        due.retain(|d| d.state == "due");
        due.sort_by(|a, b| a.due_at.cmp(&b.due_at));
        let mut upcoming: Vec<DoseView> =
            doses.iter().filter(|d| d.state == "upcoming" || d.state == "postponed").cloned().collect();
        upcoming.sort_by(|a, b| a.due_at.cmp(&b.due_at));
        let next = due.first().cloned().or_else(|| upcoming.first().cloned());
        let (misses_in_row, _) = self.misses_in_row()?;
        Ok(Today { now: fmt(now), doses, due, next, misses_in_row, alert: self.open_alert()? })
    }

    /// Upcoming due times (for scheduling device notifications), next 24 hours.
    pub fn upcoming(&self, now: NaiveDateTime) -> Res<Vec<DoseView>> {
        self.generate(now)?;
        let s = self.settings()?;
        let mut v = self.doses_where("d.status IN ('pending','postponed') AND d.due_at > ?1", &fmt(now), now, s.grace_minutes)?;
        let limit = now + Duration::hours(24);
        v.retain(|d| parse_dt(&d.due_at).map(|t| t <= limit).unwrap_or(false));
        v.sort_by(|a, b| a.due_at.cmp(&b.due_at));
        Ok(v)
    }

    pub fn history(&self, days: i64, now: NaiveDateTime) -> Res<Vec<HistoryEvent>> {
        let since = fmt(now - Duration::days(days));
        let mut st = self
            .conn
            .prepare(
                "SELECT ev.at, ev.action, m.name, d.qty, m.form, d.date || ' ' || d.time
                 FROM dose_events ev JOIN doses d ON d.id=ev.dose_id JOIN medicines m ON m.id=d.medicine_id
                 WHERE ev.at >= ?1 ORDER BY ev.at DESC, ev.id DESC",
            )
            .map_err(e)?;
        let rows = st
            .query_map([since], |r| {
                Ok(HistoryEvent {
                    at: r.get(0)?,
                    action: r.get(1)?,
                    name: r.get(2)?,
                    qty: r.get(3)?,
                    form: r.get(4)?,
                    scheduled: r.get(5)?,
                })
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn med(name: &str, times: &[&str]) -> Medicine {
        Medicine {
            id: 0,
            name: name.into(),
            form: "Tablet".into(),
            strength: "500 mg".into(),
            notation: "".into(),
            meal: "after".into(),
            times: times.iter().map(|t| MedTime { time: t.to_string(), qty: "1".into() }).collect(),
            as_needed: false,
            start_date: "2026-12-10".into(),
            days: None,
            notes: "".into(),
            active: true,
        }
    }

    fn setup() -> Db {
        let db = Db::memory().unwrap();
        let mut s = Settings::default();
        s.onboarded = true;
        s.user_name = "Lakshmi".into();
        db.save_settings(&s).unwrap();
        db
    }

    #[test]
    fn verification_gate_blocks_unconfirmed_save() {
        let db = setup();
        let err = db.save_medicine(&med("Metformin", &["08:00"]), false, at("2026-12-10 07:00")).unwrap_err();
        assert!(err.contains("tick"));
        assert!(db.medicines().unwrap().is_empty());
    }

    #[test]
    fn doses_created_and_not_backdated() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00", "21:00"]), true, at("2026-12-10 12:00")).unwrap();
        let t = db.today(at("2026-12-10 12:00")).unwrap();
        // 08:00 was before the medicine was added, so only 21:00 exists.
        assert_eq!(t.doses.len(), 1);
        assert_eq!(t.doses[0].time, "21:00");
        assert_eq!(t.next.as_ref().unwrap().time, "21:00");
    }

    #[test]
    fn grace_period_then_unconfirmed() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00"]), true, at("2026-12-10 07:00")).unwrap();
        let t = db.today(at("2026-12-10 08:10")).unwrap();
        assert_eq!(t.doses[0].state, "due");
        assert_eq!(t.due.len(), 1);
        let t = db.today(at("2026-12-10 08:31")).unwrap();
        assert_eq!(t.doses[0].state, "unconfirmed");
        assert!(t.due.is_empty());
    }

    #[test]
    fn taken_postpone_missed_recorded_with_events() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        let t = db.today(at("2026-12-10 08:05")).unwrap();
        let id = t.due[0].id;
        db.respond(id, "postpone", at("2026-12-10 08:05")).unwrap();
        let t = db.today(at("2026-12-10 08:06")).unwrap();
        assert_eq!(t.doses[0].state, "postponed");
        assert_eq!(t.doses[0].due_at, "2026-12-10 08:15:00");
        let t = db.today(at("2026-12-10 08:16")).unwrap();
        assert_eq!(t.due[0].id, id);
        db.respond(id, "taken", at("2026-12-10 08:16")).unwrap();
        let h = db.history(7, at("2026-12-10 08:20")).unwrap();
        let actions: Vec<_> = h.iter().map(|e| e.action.as_str()).collect();
        assert_eq!(actions, vec!["taken", "postponed"]);
    }

    #[test]
    fn caregiver_alert_after_threshold_and_reset() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        // 08:00 missed explicitly, 13:00 left unanswered past grace.
        let t = db.today(at("2026-12-10 08:01")).unwrap();
        db.respond(t.due[0].id, "missed", at("2026-12-10 08:01")).unwrap();
        assert!(db.today(at("2026-12-10 09:00")).unwrap().alert.is_none());
        let t = db.today(at("2026-12-10 14:00")).unwrap();
        let alert = t.alert.expect("alert expected after 2 misses");
        assert_eq!(alert.miss_count, 2);
        assert!(alert.message.contains("Lakshmi"));
        db.close_alert(alert.id, "sent", at("2026-12-10 14:01")).unwrap();
        let t = db.today(at("2026-12-10 14:02")).unwrap();
        assert!(t.alert.is_none());
        assert_eq!(t.misses_in_row, 0);
    }

    #[test]
    fn taken_dose_breaks_the_miss_run() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        let t = db.today(at("2026-12-10 08:01")).unwrap();
        db.respond(t.due[0].id, "missed", at("2026-12-10 08:01")).unwrap();
        let t = db.today(at("2026-12-10 13:01")).unwrap();
        db.respond(t.due[0].id, "taken", at("2026-12-10 13:01")).unwrap();
        let t = db.today(at("2026-12-10 21:40")).unwrap();
        assert_eq!(t.misses_in_row, 1);
        assert!(t.alert.is_none());
    }

    #[test]
    fn course_length_and_closed_days() {
        let db = setup();
        let mut m = med("Amoxicillin", &["08:00"]);
        m.days = Some(2);
        db.save_medicine(&m, true, at("2026-12-10 07:00")).unwrap();
        // App not opened again until the 13th: 10th and 11th are created and count as unconfirmed, 12th+ is past the course.
        let t = db.today(at("2026-12-13 09:00")).unwrap();
        assert!(t.doses.is_empty());
        let (n, _) = db.misses_in_row().unwrap();
        assert_eq!(n, 2);
    }

    fn sms_setup() -> Db {
        let db = setup();
        let mut s = db.settings().unwrap();
        s.auto_sms = true;
        s.caregiver_phone = "9876543210".into();
        db.save_settings(&s).unwrap();
        db
    }

    #[test]
    fn old_settings_without_auto_sms_still_load() {
        let db = Db::memory().unwrap();
        db.conn
            .execute(
                "INSERT INTO settings(key,value) VALUES('app', ?1)",
                [r#"{"onboarded":true,"user_name":"Lakshmi","caregiver_name":"","caregiver_phone":"1","grace_minutes":45,"miss_threshold":3,"snooze_minutes":10,"voice":true,"morning":"07:00","afternoon":"13:00","evening":"18:00","night":"21:00"}"#],
            )
            .unwrap();
        let s = db.settings().unwrap();
        assert_eq!(s.user_name, "Lakshmi");
        assert_eq!(s.grace_minutes, 45);
        assert!(!s.auto_sms);
    }

    #[test]
    fn sms_planned_for_the_dose_that_would_reach_threshold() {
        let db = sms_setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        // Threshold 2, nothing missed yet: the 2nd unanswered dose (13:00) triggers it, after its 30 min grace.
        let p = db.planned_sms(at("2026-12-10 07:30")).unwrap().unwrap();
        assert_eq!(p.at, "2026-12-10 13:31:00");
        assert_eq!(p.phone, "9876543210");
        assert!(p.message.contains("Lakshmi") && p.message.contains("Metformin at 13:00"));
    }

    #[test]
    fn sms_plan_moves_when_a_dose_is_taken_or_missed() {
        let db = sms_setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        let t = db.today(at("2026-12-10 08:05")).unwrap();
        db.respond(t.due[0].id, "taken", at("2026-12-10 08:05")).unwrap();
        // 08:00 taken: now 13:00 and 21:00 must both be missed.
        assert_eq!(db.planned_sms(at("2026-12-10 08:06")).unwrap().unwrap().at, "2026-12-10 21:31:00");
        let t = db.today(at("2026-12-10 13:05")).unwrap();
        db.respond(t.due[0].id, "missed", at("2026-12-10 13:05")).unwrap();
        // One miss already: the next unanswered dose (21:00) completes the run.
        assert_eq!(db.planned_sms(at("2026-12-10 13:06")).unwrap().unwrap().at, "2026-12-10 21:31:00");
    }

    #[test]
    fn no_sms_plan_when_off_or_alert_open() {
        let db = setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00"]), true, at("2026-12-10 07:00")).unwrap();
        assert!(db.planned_sms(at("2026-12-10 07:30")).unwrap().is_none(), "auto_sms is off");
        let db = sms_setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00"]), true, at("2026-12-10 07:00")).unwrap();
        db.today(at("2026-12-10 14:00")).unwrap();
        assert!(db.open_alert().unwrap().is_some());
        assert!(db.planned_sms(at("2026-12-10 14:00")).unwrap().is_none(), "open alert is sent now, not planned");
    }

    #[test]
    fn sms_sent_by_phone_closes_alert_and_resets() {
        let db = sms_setup();
        db.save_medicine(&med("Metformin", &["08:00", "13:00", "21:00"]), true, at("2026-12-10 07:00")).unwrap();
        // App closed all day; phone sent the SMS at 13:31. App opens at 15:00.
        db.refresh(at("2026-12-10 15:00")).unwrap();
        assert!(db.open_alert().unwrap().is_some());
        db.mark_alert_sent_by_phone(at("2026-12-10 13:31")).unwrap();
        let t = db.today(at("2026-12-10 15:00")).unwrap();
        assert!(t.alert.is_none());
        assert_eq!(t.misses_in_row, 0);
    }

    #[test]
    fn data_survives_reopen() {
        let dir = std::env::temp_dir().join(format!("medicare-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        {
            let db = Db::open(&path).unwrap();
            db.save_medicine(&med("Metformin", &["08:00"]), true, at("2026-12-10 07:00")).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.medicines().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
