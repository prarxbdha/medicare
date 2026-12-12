# Adds the SMS permissions, the alarm receivers and camera access to the generated
# AndroidManifest.xml. Run by the GitHub workflow after `tauri android init`.
import pathlib, re, sys

path = pathlib.Path(sys.argv[1])
xml = path.read_text()

perms = [
    "android.permission.SEND_SMS",
    "android.permission.SCHEDULE_EXACT_ALARM",
    "android.permission.RECEIVE_BOOT_COMPLETED",
]
for p in perms:
    if p not in xml:
        xml = re.sub(r"(<manifest[^>]*>)", r'\1\n    <uses-permission android:name="%s" />' % p, xml, count=1)

# The phone does not need to be able to make calls to send SMS.
if "android.hardware.telephony" not in xml:
    xml = re.sub(r"(<manifest[^>]*>)", r'\1\n    <uses-feature android:name="android.hardware.telephony" android:required="false" />', xml, count=1)

# Android 11+ hides other apps unless declared: without this, "Scan prescription"
# cannot find the camera app and falls back to the file picker.
if "android.media.action.IMAGE_CAPTURE" not in xml:
    queries = """
    <queries>
        <intent>
            <action android:name="android.media.action.IMAGE_CAPTURE" />
        </intent>
    </queries>
"""
    xml = xml.replace("<application", queries + "\n    <application", 1)

receiver = """
        <receiver android:name="com.dsce.medicare.SmsAlarmReceiver" android:exported="false" />
        <receiver android:name="com.dsce.medicare.SmsBootReceiver" android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.BOOT_COMPLETED" />
            </intent-filter>
        </receiver>
"""
if "SmsAlarmReceiver" not in xml:
    xml = xml.replace("</application>", receiver + "    </application>", 1)

path.write_text(xml)
print("Patched", path)
