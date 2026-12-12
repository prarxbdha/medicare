# MediCare: Smart Medicine Reminder

Offline-first Android medicine reminder for elderly users.
Community Project (1BCP308), Dept. of ISE, DSCE Bengaluru.

**Stack:** Tauri 2 (mobile interface) · Rust (application logic) · SQLite (local storage)
**Design:** black and white only, large text (Atkinson Hyperlegible font), large buttons.

## What it does

| Feature | Where in the code |
|---|---|
| Onboarding: your name, caregiver, usual times | `src/main.js` → `screenOnboarding` |
| Home: next medicine in large type, "Take now" card, today's list | `screenHome` |
| Add medicine by **typing** or by **scanning a prescription** (offline OCR) | `screenAdd`, `src/ocr.js` |
| Reads Indian shorthand: `1-0-1`, `½-0-½`, `1-1-1-1`, OD, BD, TDS, QID, HS, SOS, AC/PC | `src-tauri/src/schedule.rs` |
| **Verification gate**: nothing is scheduled until the user ticks "I have checked" | `db.rs` → `save_medicine` |
| Full-screen reminder, spoken aloud, plus device notification | `openReminder`, `src/notify.js` |
| Taken / Later / Skipped, every answer saved with a timestamp | `db.rs` → `respond`, `dose_events` table |
| Grace period: unanswered reminders become "Not confirmed" | `db.rs` → `refresh` |
| Caregiver alert after N missed or unconfirmed doses in a row (opens SMS or WhatsApp) | `db.rs` → `check_alert`, `alertCard` |
| **Automatic caregiver SMS** (Android): sent by the phone itself, even when the app is closed | `db.rs` → `planned_sms`, `src-tauri/src/sms.rs`, `src-tauri/android/SmsPlugin.kt` |
| 7-day history | `screenHistory` |
| Settings: text size, caregiver, threshold, grace period, voice, times | `screenSettings` |

## 1. Install the tools (once)

1. **VS Code**. When you open this folder it will suggest the *Tauri* and *rust-analyzer* extensions. Install them.
2. **Node.js 20 or newer**: https://nodejs.org
3. **Rust**: https://rustup.rs
4. On Windows, the **Microsoft C++ Build Tools** and **WebView2**. See https://v2.tauri.app/start/prerequisites/
5. For Android: **Android Studio** with SDK Platform, Platform-Tools, Build-Tools, Command-line Tools and **NDK (Side by side)**. Set the `JAVA_HOME`, `ANDROID_HOME` and `NDK_HOME` environment variables as described at https://v2.tauri.app/start/prerequisites/#android, then run:
   ```
   rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
   ```

## 2. Run it

Open a terminal in VS Code (**Terminal → New Terminal**) inside this folder:

```bash
npm install                 # also copies the offline OCR files into public/ocr
```

| Goal | Command |
|---|---|
| Quick look at the screens in a browser (no Rust needed; uses a preview store, not SQLite) | `npm run dev`, then open http://localhost:1420 |
| Desktop window with the real Rust + SQLite backend | `npm run tauri dev` |
| **Android**, first time only | `npm run tauri android init` |
| Run on a phone (USB debugging on) or emulator | `npm run tauri android dev` |
| Build an installable APK | `npm run tauri android build -- --apk` |
| Run the Rust unit tests (parsing, verification gate, grace period, alerts, restart) | `cd src-tauri` then `cargo test` |

The APK ends up under `src-tauri/gen/android/app/build/outputs/apk/`.

## Get the APK from GitHub (no Android Studio needed)

The file `.github/workflows/android.yml` makes GitHub build the APK for you, for free.

1. Make a free account at https://github.com and create a **new repository** (for example `medicare`). Leave it empty: no README, no .gitignore.
2. In VS Code, open a terminal in this `medicare` folder and run these commands (use the repository address GitHub shows you):
   ```
   git init
   git add .
   git commit -m "MediCare app"
   git branch -M main
   git remote add origin https://github.com/YOUR-NAME/medicare.git
   git push -u origin main
   ```
   (If `git` is not found, install it from https://git-scm.com and restart VS Code.)
3. On GitHub, open the repository's **Actions** tab. A run called **Build Android APK** starts by itself and takes about 15–25 minutes the first time.
4. When it shows a green tick, open the run and scroll down to **Artifacts**. Download **MediCare-apk** (a zip) and unzip it to get **MediCare.apk**.
5. Copy `MediCare.apk` to the phone and open it. Android will ask to allow installing from this source; allow it.

Each push builds a new APK. Every build is signed with a new key, so **uninstall the old app before installing a new build** (doing so also clears its data). To keep one key, add two repository secrets (Settings → Secrets and variables → Actions): `ANDROID_KEYSTORE_BASE64` (your .jks file in base64, key alias `medicare`) and `ANDROID_KEYSTORE_PASSWORD`.

## Project layout

```
index.html               app shell
src/main.js              all screens and button handling
src/style.css            black-and-white, large-type styles
src/api.js               calls into Rust (falls back to preview-store.js in a plain browser)
src/preview-store.js     browser-preview stand-in for the Rust backend (not used in the app)
src/ocr.js               Tesseract OCR, fully offline
src/notify.js            notifications and text-to-speech
scripts/copy-ocr-assets.js   copies OCR engine + English data into public/ocr
src-tauri/src/lib.rs     Tauri commands
src-tauri/src/db.rs      SQLite tables and dose rules (with tests)
src-tauri/src/schedule.rs    prescription and notation parsing (with tests)
src-tauri/tauri.conf.json    app name, id, window
src-tauri/capabilities/      permissions (notifications, opening SMS/WhatsApp)
.github/workflows/android.yml  builds the APK on GitHub
```

## Data (SQLite, on the device)

`medicines` (verified schedules) · `doses` (one row per scheduled dose, with status) · `dose_events` (every Taken / Postponed / Missed / Unconfirmed answer, with time) · `alerts` (caregiver alerts) · `settings`.

## Things to check on a real phone

- **Voice:** spoken reminders use the browser speech engine. Desktop and Chrome support it. Android's built-in WebView often does **not**. If reminders are silent on your phone, you will need a native text-to-speech plugin for Tauri.
- **Notifications:** on Android, the next 24 hours of reminders are handed to the system, so they appear even when the app is closed. Allow notifications when asked (Settings → "Allow notifications"). Some phones (Xiaomi, Oppo, Vivo and others) also need battery optimisation turned off for MediCare.
- **Caregiver alert:** by default MediCare opens SMS or WhatsApp with the message written, and the user presses Send. With **Settings → Send an SMS to the caregiver automatically** turned on, the phone sends the SMS itself (Android asks for SMS permission once). It works out in advance when the alert would be due and sets an Android alarm, so the SMS goes out even when MediCare is closed. Every answer in the app moves or cancels that alarm. It needs a SIM with signal and costs a normal SMS. Some phones also need Settings → Apps → MediCare → *Alarms & reminders* allowed for the SMS to go out on time.
- **OCR** works best on clear, printed prescriptions. Handwriting is often misread, which is why every detail must be checked before saving.

MediCare is a reminder and tracking aid. It does not diagnose, prescribe or change a doctor's instructions.
