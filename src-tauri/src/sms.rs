//! Automatic caregiver SMS. On Android this talks to SmsPlugin.kt; on other
//! platforms every call does nothing, so the desktop app still builds and runs.

use serde::Deserialize;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime,
};

use crate::db::PlannedSms;

pub struct Sms<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    _r: std::marker::PhantomData<fn() -> R>,
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("sms")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            let sms = Sms::<R> { handle: api.register_android_plugin("com.dsce.medicare", "SmsPlugin")? };
            #[cfg(not(target_os = "android"))]
            let sms = {
                let _ = &api;
                Sms::<R> { _r: std::marker::PhantomData }
            };
            app.manage(sms);
            Ok(())
        })
        .build()
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct SentEntry {
    pub id: i64,
    /// Epoch milliseconds.
    pub at: i64,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct SentLog {
    entries: Vec<SentEntry>,
}

/// Local "YYYY-MM-DD HH:MM:SS" to epoch milliseconds.
#[allow(dead_code)]
fn to_millis(local: &str) -> Option<i64> {
    use chrono::TimeZone;
    let dt = chrono::NaiveDateTime::parse_from_str(local, "%Y-%m-%d %H:%M:%S").ok()?;
    chrono::Local.from_local_datetime(&dt).earliest().map(|d| d.timestamp_millis())
}

impl<R: Runtime> Sms<R> {
    pub fn supported(&self) -> bool {
        cfg!(target_os = "android")
    }

    /// "granted", "denied", "prompt", "prompt-with-rationale" or "unsupported".
    pub async fn permission(&self, request: bool) -> String {
        #[cfg(target_os = "android")]
        {
            let cmd = if request { "requestPermissions" } else { "checkPermissions" };
            let r: Result<serde_json::Value, _> = self
                .handle
                .run_mobile_plugin_async(cmd, serde_json::json!({ "permissions": ["sms"] }))
                .await;
            match r {
                Ok(v) => v.get("sms").and_then(|s| s.as_str()).unwrap_or("denied").to_string(),
                Err(e) => format!("error: {e}"),
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = request;
            "unsupported".to_string()
        }
    }

    pub async fn send(&self, phone: &str, message: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<serde_json::Value>("send", serde_json::json!({ "phone": phone, "message": message }))
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (phone, message);
            Err("Automatic SMS works only on Android phones".into())
        }
    }

    /// Replace the planned SMS (at most one) held by Android's alarm service.
    pub async fn schedule(&self, plan: Option<PlannedSms>) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            let items: Vec<serde_json::Value> = plan
                .into_iter()
                .filter_map(|p| {
                    to_millis(&p.at).map(|at| {
                        serde_json::json!({ "id": p.id, "at": at, "phone": p.phone, "message": p.message })
                    })
                })
                .collect();
            let items = serde_json::to_string(&items).map_err(|e| e.to_string())?;
            self.handle
                .run_mobile_plugin_async::<serde_json::Value>("schedule", serde_json::json!({ "items": items }))
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = plan;
            Ok(())
        }
    }

    /// SMS the phone sent on its own since the last check (and clear the list).
    pub async fn take_sent_log(&self) -> Vec<SentEntry> {
        #[cfg(target_os = "android")]
        {
            self.handle
                .run_mobile_plugin_async::<SentLog>("takeSentLog", serde_json::json!({}))
                .await
                .map(|l| l.entries)
                .unwrap_or_default()
        }
        #[cfg(not(target_os = "android"))]
        {
            Vec::new()
        }
    }
}
