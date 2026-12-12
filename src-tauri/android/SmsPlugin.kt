// MediCare: automatic caregiver SMS (Android only).
// Copied into the generated Android project by .github/workflows/android.yml.
package com.dsce.medicare

import android.Manifest
import android.app.Activity
import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.telephony.SmsManager
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import org.json.JSONObject

@InvokeArg
class SendArgs {
  lateinit var phone: String
  lateinit var message: String
}

@InvokeArg
class ScheduleArgs {
  // JSON array of {id, at (epoch millis), phone, message}
  lateinit var items: String
}

@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.SEND_SMS], alias = "sms")])
class SmsPlugin(private val activity: Activity) : Plugin(activity) {

  @Command
  fun send(invoke: Invoke) {
    val args = invoke.parseArgs(SendArgs::class.java)
    try {
      SmsSender.send(activity, args.phone, args.message)
      val r = JSObject()
      r.put("sent", true)
      invoke.resolve(r)
    } catch (e: Exception) {
      invoke.reject(e.message ?: "Could not send SMS")
    }
  }

  @Command
  fun schedule(invoke: Invoke) {
    val args = invoke.parseArgs(ScheduleArgs::class.java)
    try {
      SmsSender.replaceSchedule(activity, JSONArray(args.items))
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message ?: "Could not schedule SMS")
    }
  }

  @Command
  fun takeSentLog(invoke: Invoke) {
    val r = JSObject()
    r.put("entries", SmsSender.takeLog(activity))
    invoke.resolve(r)
  }
}

object SmsSender {
  private const val PREFS = "medicare_sms"
  private const val TAG = "MediCareSms"

  fun hasPermission(ctx: Context): Boolean =
    ctx.checkSelfPermission(Manifest.permission.SEND_SMS) == PackageManager.PERMISSION_GRANTED

  private fun manager(ctx: Context): SmsManager =
    if (Build.VERSION.SDK_INT >= 31) ctx.getSystemService(SmsManager::class.java)
    else @Suppress("DEPRECATION") SmsManager.getDefault()

  fun send(ctx: Context, phone: String, message: String) {
    if (!hasPermission(ctx)) throw SecurityException("SMS permission not given")
    val sms = manager(ctx)
    val parts = sms.divideMessage(message)
    if (parts.size > 1) sms.sendMultipartTextMessage(phone, null, parts, null, null)
    else sms.sendTextMessage(phone, null, message, null, null)
  }

  private fun pendingIntent(ctx: Context, item: JSONObject): PendingIntent {
    val intent = Intent(ctx, SmsAlarmReceiver::class.java).apply {
      action = "com.dsce.medicare.SEND_ALERT_SMS"
      putExtra("id", item.getInt("id"))
      putExtra("phone", item.getString("phone"))
      putExtra("message", item.getString("message"))
    }
    return PendingIntent.getBroadcast(
      ctx, item.getInt("id"), intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
  }

  private fun setAlarm(ctx: Context, item: JSONObject) {
    val am = ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
    val at = item.getLong("at")
    val pi = pendingIntent(ctx, item)
    if (Build.VERSION.SDK_INT >= 31 && !am.canScheduleExactAlarms()) {
      am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
    } else {
      am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
    }
  }

  /** Cancel every planned alert SMS and plan the new list instead. */
  fun replaceSchedule(ctx: Context, items: JSONArray) {
    val am = ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
    val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val old = JSONArray(prefs.getString("scheduled", "[]"))
    for (i in 0 until old.length()) am.cancel(pendingIntent(ctx, old.getJSONObject(i)))
    val now = System.currentTimeMillis()
    val keep = JSONArray()
    for (i in 0 until items.length()) {
      val item = items.getJSONObject(i)
      if (item.getLong("at") > now) {
        setAlarm(ctx, item)
        keep.put(item)
      }
    }
    prefs.edit().putString("scheduled", keep.toString()).apply()
  }

  /** Alarms are lost when the phone restarts; plan the saved ones again. */
  fun rescheduleSaved(ctx: Context) {
    val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val saved = JSONArray(prefs.getString("scheduled", "[]"))
    val now = System.currentTimeMillis()
    for (i in 0 until saved.length()) {
      val item = saved.getJSONObject(i)
      if (item.getLong("at") > now) setAlarm(ctx, item)
    }
  }

  fun recordSent(ctx: Context, id: Int) {
    val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val log = JSONArray(prefs.getString("sent", "[]"))
    log.put(JSONObject().put("id", id).put("at", System.currentTimeMillis()))
    val saved = JSONArray(prefs.getString("scheduled", "[]"))
    val rest = JSONArray()
    for (i in 0 until saved.length()) if (saved.getJSONObject(i).getInt("id") != id) rest.put(saved.getJSONObject(i))
    prefs.edit().putString("sent", log.toString()).putString("scheduled", rest.toString()).apply()
  }

  /** SMS sent by the alarm while the app was closed; the app reads and clears this. */
  fun takeLog(ctx: Context): JSONArray {
    val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val log = JSONArray(prefs.getString("sent", "[]"))
    prefs.edit().putString("sent", "[]").apply()
    return log
  }

  fun log(msg: String, e: Exception? = null) { Log.w(TAG, msg, e) }
}

/** Fires at the planned time and sends the alert SMS, even if the app is closed.
 *  Not exported: only this app's own alarms can start it. */
class SmsAlarmReceiver : BroadcastReceiver() {
  override fun onReceive(ctx: Context, intent: Intent) {
    val id = intent.getIntExtra("id", 0)
    val phone = intent.getStringExtra("phone") ?: return
    val message = intent.getStringExtra("message") ?: return
    try {
      SmsSender.send(ctx, phone, message)
      SmsSender.recordSent(ctx, id)
    } catch (e: Exception) {
      SmsSender.log("Alert SMS failed", e)
    }
  }
}

/** After a restart, plan the saved alert SMS again. Only reacts to the system's boot broadcast. */
class SmsBootReceiver : BroadcastReceiver() {
  override fun onReceive(ctx: Context, intent: Intent) {
    if (intent.action == Intent.ACTION_BOOT_COMPLETED) SmsSender.rescheduleSaved(ctx)
  }
}
