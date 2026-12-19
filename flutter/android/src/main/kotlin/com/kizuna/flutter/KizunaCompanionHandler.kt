package com.kizuna.flutter

import android.content.Context
import android.media.AudioManager
import android.location.LocationManager
import android.content.Intent
import android.os.BatteryManager
import android.provider.Settings
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * KizunaCompanionHandler - the "kizuna/companion" method channel and
 * "kizuna/companion/events" event channel: notifications/calls, media control,
 * volume, battery and location.
 */
class KizunaCompanionHandler(private val context: Context) :
    MethodChannel.MethodCallHandler, EventChannel.StreamHandler {

    private var methodChannel: MethodChannel? = null
    private var eventChannel: EventChannel? = null

    fun attach(messenger: BinaryMessenger) {
        methodChannel = MethodChannel(messenger, "kizuna/companion").also {
            it.setMethodCallHandler(this)
        }
        eventChannel = EventChannel(messenger, "kizuna/companion/events").also {
            it.setStreamHandler(this)
        }
    }

    fun detach() {
        methodChannel?.setMethodCallHandler(null)
        eventChannel?.setStreamHandler(null)
        methodChannel = null
        eventChannel = null
    }

    // ---- EventChannel.StreamHandler ----

    override fun onListen(arguments: Any?, sink: EventChannel.EventSink?) {
        KizunaNotificationListener.eventSink = sink
    }

    override fun onCancel(arguments: Any?) {
        KizunaNotificationListener.eventSink = null
    }

    // ---- MethodChannel.MethodCallHandler ----

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "companionPermissionStatus" -> result.success(hasNotificationAccess())
            "companionOpenSettings" -> {
                context.startActivity(
                    Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
                result.success(true)
            }
            "mediaStatus" ->
                result.success(KizunaNotificationListener.instance?.mediaSessions() ?: emptyList<Map<String, Any?>>())
            "mediaControl" -> {
                val action = call.argument<String>("action") ?: "pause"
                result.success(KizunaNotificationListener.instance?.mediaCommand(action) ?: false)
            }
            "volumeGet" -> {
                val audio = audioManager()
                result.success(audio.getStreamVolume(AudioManager.STREAM_MUSIC) * 100 / audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC))
            }
            "volumeSet" -> {
                val percent = call.argument<Int>("percent") ?: 50
                val audio = audioManager()
                audio.setStreamVolume(AudioManager.STREAM_MUSIC, percent * audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC) / 100, 0)
                result.success(true)
            }
            "muteGet" -> result.success(audioManager().isStreamMute(AudioManager.STREAM_MUSIC))
            "muteSet" -> {
                val muted = call.argument<Boolean>("muted") ?: false
                audioManager().adjustStreamVolume(
                    AudioManager.STREAM_MUSIC,
                    if (muted) AudioManager.ADJUST_MUTE else AudioManager.ADJUST_UNMUTE,
                    0
                )
                result.success(true)
            }
            "batteryStatus" -> {
                val battery = context.getSystemService(Context.BATTERY_SERVICE) as BatteryManager
                result.success(
                    mapOf(
                        "percent" to battery.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY),
                        "charging" to battery.isCharging,
                    )
                )
            }
            "locationGet" -> {
                try {
                    val manager = context.getSystemService(Context.LOCATION_SERVICE) as LocationManager
                    val location = manager.getLastKnownLocation(LocationManager.GPS_PROVIDER)
                        ?: manager.getLastKnownLocation(LocationManager.NETWORK_PROVIDER)
                    if (location == null) {
                        result.success(null)
                    } else {
                        result.success(
                            mapOf(
                                "latitude" to location.latitude,
                                "longitude" to location.longitude,
                                "accuracy" to location.accuracy.toDouble(),
                            )
                        )
                    }
                } catch (e: SecurityException) {
                    result.error("PERMISSION_DENIED", "Location permission not granted: ${e.message}", null)
                }
            }
            else -> result.notImplemented()
        }
    }

    private fun hasNotificationAccess(): Boolean {
        val enabled = Settings.Secure.getString(
            context.contentResolver,
            "enabled_notification_listeners"
        ) ?: return false
        return enabled.contains(context.packageName)
    }

    private fun audioManager(): AudioManager =
        context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
}
