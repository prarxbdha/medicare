//! MediCare: Tauri commands. The screens call these with `invoke(...)`.

mod db;
mod schedule;
mod sms;

use std::sync::Mutex;

use chrono::Local;
use db::{Db, Medicine, Settings};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, Wry};

struct AppState(Mutex<Db>);

type Res<T> = Result<T, String>;

fn now() -> chrono::NaiveDateTime {
    Local::now().naive_local()
}

#[derive(Serialize)]
struct NotationOut {
    #[serde(flatten)]
    parsed: schedule::NotationResult,
    times: Vec<db::MedTime>,
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Res<Settings> {
    state.0.lock().unwrap().settings()
}

/// Keep the automatic caregiver SMS in step with the database (Android only):
/// 1. note any SMS the phone sent on its own while the app was closed,
/// 2. send now if an alert is open and automatic SMS is on,
/// 3. hand Android the next planned SMS, replacing the old plan.
/// Returns the last SMS problem, if any, so the screen can show it.
async fn sync_sms(app: &AppHandle) -> Option<String> {
    let sms = app.state::<sms::Sms<Wry>>();
    if !sms.supported() {
        return None;
    }
    let state = app.state::<AppState>();
    let mut problem = None;

    let log = sms.take_sent_log().await;
    if let Some(latest) = log.iter().map(|e| e.at).max() {
        let at = chrono::DateTime::from_timestamp_millis(latest)
            .map(|d| d.with_timezone(&Local).naive_local())
            .unwrap_or_else(now);
        let db = state.0.lock().unwrap();
        let _ = db.mark_alert_sent_by_phone(at);
        let _ = db.refresh(now());
    }

    let send_now = {
        let db = state.0.lock().unwrap();
        match (db.settings(), db.open_alert()) {
            (Ok(s), Ok(Some(a))) if s.auto_sms && !s.caregiver_phone.trim().is_empty() => {
                Some((a.id, s.caregiver_phone.trim().to_string(), a.message))
            }
            _ => None,
        }
    };
    if let Some((id, phone, message)) = send_now {
        match sms.send(&phone, &message).await {
            Ok(()) => {
                let db = state.0.lock().unwrap();
                let _ = db.close_alert(id, "sent", now());
            }
            Err(e) => problem = Some(format!("Automatic SMS was not sent: {e}")),
        }
    }

    let plan = {
        let db = state.0.lock().unwrap();
        db.planned_sms(now()).ok().flatten()
    };
    if let Err(e) = sms.schedule(plan).await {
        problem.get_or_insert(format!("Could not plan the automatic SMS: {e}"));
    }
    problem
}

#[tauri::command]
async fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> Res<Settings> {
    let saved = state.0.lock().unwrap().save_settings(&settings)?;
    sync_sms(&app).await;
    Ok(saved)
}

#[derive(Serialize)]
struct SmsStatus {
    supported: bool,
    permission: String,
}

/// Check (or, with request = true, ask for) permission to send SMS.
#[tauri::command]
async fn sms_status(app: AppHandle, request: bool) -> Res<SmsStatus> {
    let sms = app.state::<sms::Sms<Wry>>();
    Ok(SmsStatus { supported: sms.supported(), permission: sms.permission(request).await })
}

/// Send a test message to the caregiver now.
#[tauri::command]
async fn sms_test(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let (phone, who) = {
        let s = state.0.lock().unwrap().settings()?;
        (s.caregiver_phone.trim().to_string(), s.user_name.trim().to_string())
    };
    if phone.is_empty() {
        return Err("Add the caregiver's mobile number first".into());
    }
    let who = if who.is_empty() { "your family member".to_string() } else { who };
    let sms = app.state::<sms::Sms<Wry>>();
    sms.send(&phone, &format!("MediCare test: automatic alerts are on. You will get an SMS if {who} misses medicine reminders.")).await
}

#[tauri::command]
fn parse_notation(state: State<AppState>, notation: String) -> Res<NotationOut> {
    let (parsed, times) = state.0.lock().unwrap().times_for_notation(&notation)?;
    Ok(NotationOut { parsed, times })
}

#[tauri::command]
fn parse_prescription(text: String) -> Vec<schedule::Suggestion> {
    schedule::parse_prescription(&text)
}

#[tauri::command]
async fn save_medicine(app: AppHandle, state: State<'_, AppState>, medicine: Medicine, confirmed: bool) -> Res<i64> {
    let id = state.0.lock().unwrap().save_medicine(&medicine, confirmed, now())?;
    sync_sms(&app).await;
    Ok(id)
}

#[tauri::command]
async fn delete_medicine(app: AppHandle, state: State<'_, AppState>, id: i64) -> Res<()> {
    state.0.lock().unwrap().delete_medicine(id)?;
    sync_sms(&app).await;
    Ok(())
}

#[tauri::command]
fn list_medicines(state: State<AppState>) -> Res<Vec<Medicine>> {
    state.0.lock().unwrap().medicines()
}

#[derive(Serialize)]
struct TodayOut {
    #[serde(flatten)]
    today: db::Today,
    sms_problem: Option<String>,
}

#[tauri::command]
async fn today(app: AppHandle, state: State<'_, AppState>) -> Res<TodayOut> {
    state.0.lock().unwrap().refresh(now())?;
    let sms_problem = sync_sms(&app).await;
    let today = state.0.lock().unwrap().today(now())?;
    Ok(TodayOut { today, sms_problem })
}

#[tauri::command]
fn upcoming(state: State<AppState>) -> Res<Vec<db::DoseView>> {
    state.0.lock().unwrap().upcoming(now())
}

#[tauri::command]
async fn respond(app: AppHandle, state: State<'_, AppState>, dose_id: i64, action: String) -> Res<()> {
    state.0.lock().unwrap().respond(dose_id, &action, now())?;
    sync_sms(&app).await;
    Ok(())
}

#[tauri::command]
fn history(state: State<AppState>, days: i64) -> Res<Vec<db::HistoryEvent>> {
    state.0.lock().unwrap().history(days, now())
}

#[tauri::command]
fn close_alert(state: State<AppState>, id: i64, status: String) -> Res<()> {
    state.0.lock().unwrap().close_alert(id, &status, now())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(sms::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Db::open(&dir.join("medicare.db"))?;
            app.manage(AppState(Mutex::new(db)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            parse_notation,
            parse_prescription,
            save_medicine,
            delete_medicine,
            list_medicines,
            today,
            upcoming,
            respond,
            history,
            close_alert,
            sms_status,
            sms_test
        ])
        .run(tauri::generate_context!())
        .expect("error while running MediCare");
}
