//! MediCare: Tauri commands. The screens call these with `invoke(...)`.

mod db;
mod schedule;

use std::sync::Mutex;

use chrono::Local;
use db::{Db, Medicine, Settings};
use serde::Serialize;
use tauri::{Manager, State};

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

#[tauri::command]
fn save_settings(state: State<AppState>, settings: Settings) -> Res<Settings> {
    state.0.lock().unwrap().save_settings(&settings)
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
fn save_medicine(state: State<AppState>, medicine: Medicine, confirmed: bool) -> Res<i64> {
    state.0.lock().unwrap().save_medicine(&medicine, confirmed, now())
}

#[tauri::command]
fn delete_medicine(state: State<AppState>, id: i64) -> Res<()> {
    state.0.lock().unwrap().delete_medicine(id)
}

#[tauri::command]
fn list_medicines(state: State<AppState>) -> Res<Vec<Medicine>> {
    state.0.lock().unwrap().medicines()
}

#[tauri::command]
fn today(state: State<AppState>) -> Res<db::Today> {
    state.0.lock().unwrap().today(now())
}

#[tauri::command]
fn upcoming(state: State<AppState>) -> Res<Vec<db::DoseView>> {
    state.0.lock().unwrap().upcoming(now())
}

#[tauri::command]
fn respond(state: State<AppState>, dose_id: i64, action: String) -> Res<()> {
    state.0.lock().unwrap().respond(dose_id, &action, now())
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
            close_alert
        ])
        .run(tauri::generate_context!())
        .expect("error while running MediCare");
}
