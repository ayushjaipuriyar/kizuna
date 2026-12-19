package com.kizuna.flutter

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import androidx.annotation.NonNull
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.MethodChannel.MethodCallHandler
import io.flutter.plugin.common.MethodChannel.Result

/** KizunaPlugin - hotspot via WifiManager LocalOnlyHotspot (API 26+). */
class KizunaPlugin : FlutterPlugin, MethodCallHandler {
    private lateinit var channel: MethodChannel
    private lateinit var context: Context
    private var companion: KizunaCompanionHandler? = null
    private var hotspotReservation: WifiManager.LocalOnlyHotspotReservation? = null

    override fun onAttachedToEngine(@NonNull binding: FlutterPlugin.FlutterPluginBinding) {
        channel = MethodChannel(binding.binaryMessenger, "kizuna/hotspot")
        channel.setMethodCallHandler(this)
        context = binding.applicationContext
        companion = KizunaCompanionHandler(context).also { it.attach(binding.binaryMessenger) }
    }

    override fun onMethodCall(@NonNull call: MethodCall, @NonNull result: Result) {
        when (call.method) {
            "hotspotEnable" -> {
                val ssid = call.argument<String>("ssid")
                val password = call.argument<String>("password")
                hotspotEnable(ssid, password, result)
            }
            "hotspotDisable" -> hotspotDisable(result)
            "hotspotStatus" -> hotspotStatus(result)
            else -> result.notImplemented()
        }
    }

    private fun hotspotEnable(ssid: String?, password: String?, result: Result) {
        val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            try {
                wifiManager.startLocalOnlyHotspot(object : WifiManager.LocalOnlyHotspotCallback() {
                    override fun onStarted(reservation: WifiManager.LocalOnlyHotspotReservation) {
                        hotspotReservation = reservation
                        val config = reservation.softApConfiguration
                        result.success(mapOf(
                            "ssid" to (config?.ssid ?: ssid ?: "Kizuna"),
                            "password" to (config?.passphrase ?: password),
                            "state" to "enabled",
                            "backend" to "android-localonlyhotspot"
                        ))
                    }
                    override fun onFailed(reason: Int) {
                        result.error("HOTSPOT_FAILED", "LocalOnlyHotspot failed: $reason", null)
                    }
                }, null)
            } catch (e: SecurityException) {
                result.error("PERMISSION_DENIED", "Missing location/nearby permission: ${e.message}", null)
            } catch (e: Exception) {
                result.error("HOTSPOT_ERROR", e.message, null)
            }
        } else {
            result.error("UNSUPPORTED", "Hotspot requires Android 8.0+", null)
        }
    }

    private fun hotspotDisable(result: Result) {
        try {
            hotspotReservation?.close()
            hotspotReservation = null
            result.success(mapOf("state" to "disabled"))
        } catch (e: Exception) {
            result.error("HOTSPOT_ERROR", e.message, null)
        }
    }

    private fun hotspotStatus(result: Result) {
        val reservation = hotspotReservation
        if (reservation != null) {
            val config = reservation.softApConfiguration
            result.success(mapOf(
                "ssid" to config?.ssid,
                "state" to "enabled",
                "backend" to "android-localonlyhotspot"
            ))
        } else {
            result.success(mapOf("state" to "disabled", "backend" to "android-localonlyhotspot"))
        }
    }

    override fun onDetachedFromEngine(@NonNull binding: FlutterPlugin.FlutterPluginBinding) {
        channel.setMethodCallHandler(null)
        companion?.detach()
        companion = null
        hotspotReservation?.close()
        hotspotReservation = null
    }
}
