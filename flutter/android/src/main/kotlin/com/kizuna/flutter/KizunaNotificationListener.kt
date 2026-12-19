package com.kizuna.flutter

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import io.flutter.plugin.common.EventChannel

/**
 * KizunaNotificationListener - forwards phone notifications and call events to
 * Dart, and (because it holds notification-access) lets the plugin read and
 * control the active media sessions.
 *
 * The user must grant notification access in Settings; see
 * `CompanionApi.hasNotificationAccess()` on the Dart side.
 */
class KizunaNotificationListener : NotificationListenerService() {

    companion object {
        @Volatile
        var eventSink: EventChannel.EventSink? = null

        @Volatile
        var instance: KizunaNotificationListener? = null

        fun isConnected(): Boolean = instance != null
    }

    override fun onListenerConnected() {
        instance = this
    }

    override fun onListenerDisconnected() {
        instance = null
    }

    override fun onDestroy() {
        instance = null
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        val notification = sbn.notification ?: return
        val extras = notification.extras ?: return
        val category = notification.category
        val isCall = category == Notification.CATEGORY_CALL
        eventSink?.success(
            mapOf(
                "type" to if (isCall) "call" else "notification",
                "package" to sbn.packageName,
                "title" to extras.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
                "text" to extras.getCharSequence(Notification.EXTRA_TEXT)?.toString(),
                "category" to category,
                "time" to sbn.postTime,
                "ongoing" to sbn.isOngoing,
            )
        )
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification) {
        eventSink?.success(
            mapOf(
                "type" to "notification_removed",
                "package" to sbn.packageName,
                "time" to sbn.postTime,
            )
        )
    }

    /** All media controllers visible through notification access. */
    private fun mediaControllers(): List<MediaController> {
        val manager = getSystemService(Context.MEDIA_SESSION_SERVICE) as? MediaSessionManager ?: return emptyList()
        val component = ComponentName(this, KizunaNotificationListener::class.java)
        return try {
            manager.getActiveSessions(component)
        } catch (_: SecurityException) {
            emptyList()
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun mediaSessions(): List<Map<String, Any?>> = mediaControllers().map { controller ->
        val metadata = controller.metadata
        mapOf(
            "package" to controller.packageName,
            "title" to metadata?.getString(android.media.MediaMetadata.METADATA_KEY_TITLE),
            "artist" to metadata?.getString(android.media.MediaMetadata.METADATA_KEY_ARTIST),
            "playing" to (controller.playbackState?.state == android.media.session.PlaybackState.STATE_PLAYING),
        )
    }

    /** action: play, pause, next, previous. Returns true if a session handled it. */
    fun mediaCommand(action: String): Boolean {
        var handled = false
        for (controller in mediaControllers()) {
            val controls = controller.transportControls ?: continue
            when (action) {
                "play" -> controls.play()
                "pause" -> controls.pause()
                "next" -> controls.skipToNext()
                "previous" -> controls.skipToPrevious()
            }
            handled = true
        }
        return handled
    }
}
