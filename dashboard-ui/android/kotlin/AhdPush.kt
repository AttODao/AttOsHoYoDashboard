package dev.dioxus.main

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import org.json.JSONObject
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * Closed-app UnifiedPush integration using the official connector (3.0.0) and embedded FCM
 * distributor (3.0.0), while preserving any external distributor the user explicitly chose.
 *
 * Endpoints are persisted synchronously (`pending_endpoint`) and uploaded via expedited
 * [AhdSyncJob] using the device-scoped bearer token (`AhdDeviceTokenStore`). Encrypted RFC 8291
 * payloads render/dismiss synchronously inside [AhdPushService.onMessage] before returning so
 * closed or off-VPN phones show notifications immediately without needing to poll first.
 * MainActivity.kt must not reference this file (two-pass dx compile order).
 */
object AhdPush {
    private const val TAG = "AHD"
    private const val INSTANCE = "default"
    private fun prefs(context: Context) = context.getSharedPreferences("ahd_push", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, block: () -> T): T = try { block() } catch (error: Throwable) {
        Log.w(TAG, "Push operation failed: ${error.javaClass.name}: ${error.message?.take(200)}")
        fallback
    }

    init {
        // Ensure periodic 15-minute inbox polls also flush any pending endpoint upload.
        AhdInbox.beforePollHook = { context -> flushPending(context) }
    }

    private fun changed() { AhdPageEvents.listener?.invoke("push") }

    /**
     * Distributor selection:
     * 1. Saved connector distributor (or legacy AHD saved external distributor) if still installed.
     * 2. Embedded FCM distributor (this app's package) when available.
     * 3. First external distributor otherwise.
     */
    fun selectDistributor(
        packageName: String,
        available: List<String>,
        saved: String?,
        legacySaved: String?,
    ): String? {
        saved?.takeIf { it in available }?.let { return it }
        legacySaved?.takeIf { it != packageName && it in available }?.let { return it }
        if (packageName in available) return packageName
        return available.firstOrNull { it != packageName }
    }

    private fun label(context: Context, packageName: String): String =
        if (packageName == context.packageName) "Google"
        else try {
            context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(packageName, 0)).toString()
        } catch (error: Throwable) { packageName }

    private fun isWanted(context: Context): Boolean = prefs(context).getBoolean("wanted", true)

    /** {"wanted","status","distributor","reason"?}: off, no_distributor, waiting, registering, active, failed. */
    @JvmStatic fun state(context: Context): String = guarded("{\"wanted\":true,\"status\":\"off\"}") {
        val prefs = prefs(context)
        val wanted = isWanted(context)
        val available = UnifiedPush.getDistributors(context)
        val chosen = selectDistributor(
            context.packageName,
            available,
            UnifiedPush.getSavedDistributor(context),
            prefs.getString("distributor", null),
        )
        val status = when {
            !wanted -> "off"
            chosen == null -> "no_distributor"
            AhdInbox.state(context) == null -> "waiting"
            else -> prefs.getString("status", "registering") ?: "registering"
        }
        val json = JSONObject().put("wanted", wanted).put("status", status)
        if (status == "failed") json.put("reason", prefs.getString("reason", "") ?: "")
        if (chosen != null) json.put("distributor", label(context, chosen))
        json.toString()
    }

    /** Push Health diagnostics payload for the Notifications/Settings UI card. */
    @JvmStatic fun diagnosticsJson(context: Context): String = guarded("{}") {
        val prefs = prefs(context)
        val wanted = isWanted(context)
        val available = UnifiedPush.getDistributors(context)
        val chosen = selectDistributor(
            context.packageName,
            available,
            UnifiedPush.getSavedDistributor(context),
            prefs.getString("distributor", null),
        )
        val deviceRegistered = AhdInbox.state(context) != null
        val pushStatus = when {
            !wanted -> "off"
            chosen == null -> "no_distributor"
            !deviceRegistered -> "waiting"
            else -> prefs.getString("status", "registering") ?: "registering"
        }
        JSONObject()
            .put("permission_granted", AhdNotifications.permissionGranted(context))
            .put("battery_unrestricted", AhdNotifications.batteryUnrestricted(context))
            .put("device_registered", deviceRegistered)
            .put("has_device_token", AhdInbox.hasDeviceToken(context))
            .put("push_wanted", wanted)
            .put("push_status", pushStatus)
            .put("push_reason", prefs.getString("reason", "") ?: "")
            .put("distributor", if (chosen != null) label(context, chosen) else JSONObject.NULL)
            .put("pending_endpoint", !prefs.getString("pending_endpoint", null).isNullOrEmpty())
            .put("last_push_at_ms", prefs.getLong("last_push_at", 0L))
            .put("last_poll_at_ms", AhdInbox.lastPollAtMs(context))
            .toString()
    }

    /** The switch on the Notifications page ("true"/"false"). Off also removes the server's copy. */
    @JvmStatic fun setWanted(context: Context, value: String): Boolean = guarded(false) {
        val wanted = value == "true"
        prefs(context).edit().putBoolean("wanted", wanted).commit()
        if (wanted) {
            sync(context)
        } else {
            forgetLocal(context, keepWanted = true)
            prefs(context).edit().putBoolean("pending_unregister", true).commit()
            AhdSyncJob.enqueue(context)
        }
        changed()
        true
    }

    /** Forces a fresh registration with the distributor and VAPID key fetch. */
    @JvmStatic fun reregister(context: Context): Boolean = guarded(false) {
        if (!isWanted(context)) {
            prefs(context).edit().putBoolean("wanted", true).commit()
        }
        prefs(context).edit().putString("status", "registering").remove("reason").commit()
        changed()
        sync(context)
    }

    /**
     * (Re-)registers with the distributor while wanted and the inbox is registered: fetches
     * VAPID from the server (or reuses persisted VAPID when offline) and registers.
     */
    @JvmStatic fun sync(context: Context): Boolean = guarded(false) {
        if (!isWanted(context) || AhdInbox.state(context) == null) return@guarded false
        val available = UnifiedPush.getDistributors(context)
        val distributor = selectDistributor(
            context.packageName,
            available,
            UnifiedPush.getSavedDistributor(context),
            prefs(context).getString("distributor", null),
        )
        if (distributor == null) {
            setStatus(context, "no_distributor", null)
            return@guarded false
        }
        val app = context.applicationContext
        Thread {
            AhdBgGuard.enter()
            try {
                guarded(Unit) {
                    val response = AhdInbox.deviceRequest(app, "GET", "/push", null)
                    val vapid = if (response != null && response.first == 200) {
                        JSONObject(response.second).getString("vapid_public_key")
                    } else {
                        prefs(app).getString("vapid", null)
                    }
                    if (vapid.isNullOrEmpty()) {
                        fail(app, "server")
                    } else {
                        registerWith(app, distributor, vapid)
                    }
                }
            } finally {
                AhdBgGuard.leave()
            }
        }.start()
        true
    }

    /** Called on BOOT_COMPLETED / MY_PACKAGE_REPLACED using persisted VAPID without network. */
    fun restore(context: Context) {
        guarded(Unit) {
            if (!isWanted(context) || AhdInbox.state(context) == null) return@guarded
            val vapid = prefs(context).getString("vapid", null) ?: return@guarded
            val available = UnifiedPush.getDistributors(context)
            val distributor = selectDistributor(
                context.packageName,
                available,
                UnifiedPush.getSavedDistributor(context),
                prefs(context).getString("distributor", null),
            ) ?: return@guarded
            registerWith(context, distributor, vapid)
        }
    }

    @Synchronized private fun registerWith(context: Context, distributor: String, vapid: String) {
        val prefs = prefs(context)
        val prevStatus = prefs.getString("status", null)
        val nextStatus = if (prevStatus == "active" && prefs.getString("vapid", null) == vapid &&
            prefs.getString("distributor", null) == distributor) "active" else "registering"
        prefs.edit()
            .putString("distributor", distributor)
            .putString("vapid", vapid)
            .putString("status", nextStatus)
            .remove("reason")
            .remove("pending_unregister")
            .commit()
        UnifiedPush.saveDistributor(context, distributor)
        UnifiedPush.register(context, INSTANCE, "AHD", vapid)
        changed()
    }

    /** Ends the distributor registration when the inbox registration ends (sign-out, server change). */
    @JvmStatic fun stop(context: Context): Boolean = guarded(false) {
        val cleared = forgetLocal(context, keepWanted = true)
        changed()
        cleared
    }

    @Synchronized private fun forgetLocal(context: Context, keepWanted: Boolean): Boolean {
        guarded(Unit) { UnifiedPush.unregister(context, INSTANCE) }
        val prefs = prefs(context)
        val wanted = prefs.getBoolean("wanted", true)
        val edit = prefs.edit().clear()
        if (keepWanted) edit.putBoolean("wanted", wanted)
        return edit.commit()
    }

    fun savePendingEndpoint(context: Context, endpoint: String, p256dh: String, auth: String) {
        prefs(context).edit()
            .putString("endpoint", endpoint)
            .putString("pending_endpoint", endpoint)
            .putString("pending_p256dh", p256dh)
            .putString("pending_auth", auth)
            .putLong("endpoint_received_at", System.currentTimeMillis())
            .remove("pending_unregister")
            .commit()
    }

    fun recordPushReceived(context: Context) {
        prefs(context).edit().putLong("last_push_at", System.currentTimeMillis()).commit()
    }

    fun markPendingUnregister(context: Context) {
        prefs(context).edit()
            .remove("pending_endpoint")
            .remove("pending_p256dh")
            .remove("pending_auth")
            .putBoolean("pending_unregister", true)
            .putString("status", "failed")
            .putString("reason", "unregistered")
            .commit()
        changed()
    }

    /**
     * Uploads any queued endpoint or unregister action via the device-scoped bearer token.
     * Returns true when nothing remains pending (or permanent error), false when a transient
     * failure should be rescheduled by [AhdSyncJob].
     */
    @Synchronized fun flushPending(context: Context): Boolean = guarded(false) {
        val prefs = prefs(context)
        if (prefs.getBoolean("pending_unregister", false)) {
            if (AhdInbox.state(context) == null) {
                prefs.edit().remove("pending_unregister").commit()
                return@guarded true
            }
            val res = AhdInbox.deviceRequest(context, "DELETE", "/push", null)
            return@guarded when (res?.first) {
                200, 204, 404 -> {
                    prefs.edit().remove("pending_unregister").commit()
                    true
                }
                else -> false
            }
        }
        val endpoint = prefs.getString("pending_endpoint", null) ?: return@guarded true
        if (!isWanted(context)) {
            prefs.edit().remove("pending_endpoint").remove("pending_p256dh").remove("pending_auth").commit()
            return@guarded true
        }
        val p256dh = prefs.getString("pending_p256dh", "") ?: ""
        val auth = prefs.getString("pending_auth", "") ?: ""
        val body = JSONObject().put("endpoint", endpoint).put("p256dh", p256dh).put("auth", auth).toString()
        val response = AhdInbox.deviceRequest(context, "PUT", "/push", body)
        Log.i(TAG, "push endpoint upload: ${response?.first ?: "unreachable"}")
        when (response?.first) {
            200, 204 -> {
                prefs.edit()
                    .remove("pending_endpoint")
                    .remove("pending_p256dh")
                    .remove("pending_auth")
                    .putString("status", "active")
                    .remove("reason")
                    .commit()
                changed()
                true
            }
            400 -> {
                prefs.edit()
                    .remove("pending_endpoint")
                    .remove("pending_p256dh")
                    .remove("pending_auth")
                    .putString("status", "failed")
                    .putString("reason", "rejected")
                    .commit()
                changed()
                true
            }
            404 -> {
                prefs.edit().remove("pending_endpoint").remove("pending_p256dh").remove("pending_auth").commit()
                AhdInbox.stop(context)
                changed()
                true
            }
            else -> {
                prefs.edit().putString("status", "registering").commit()
                changed()
                false
            }
        }
    }

    fun fail(context: Context, reason: String) {
        setStatus(context, "failed", reason)
    }

    private fun setStatus(context: Context, status: String, reason: String?) {
        val edit = prefs(context).edit().putString("status", status)
        if (reason != null) edit.putString("reason", reason) else edit.remove("reason")
        edit.commit()
        changed()
    }
}

class AhdPushService : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        val keys = endpoint.pubKeySet
        if (keys == null) {
            AhdPush.fail(applicationContext, "keys")
            return
        }
        AhdPush.savePendingEndpoint(applicationContext, endpoint.url, keys.pubKey, keys.auth)
        AhdSyncJob.enqueue(applicationContext)
    }

    override fun onMessage(message: PushMessage, instance: String) {
        // Only messages encrypted with this installation's RFC 8291 key count.
        if (!message.decrypted) return
        val app = applicationContext
        Log.i("AHD", "push message received")
        AhdPush.recordPushReceived(app)
        val text = String(message.content, Charsets.UTF_8)
        // Render or dismiss synchronously BEFORE returning so process unbind cannot drop it.
        AhdNotifications.handleDirectPayload(app, text)
        AhdPageEvents.listener?.invoke("push")
        // Enqueue expedited sync for inbox catch-up and widget refresh when reachable.
        AhdSyncJob.enqueue(app)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        AhdPush.fail(applicationContext, reason.name)
        Log.w("AHD", "push registration failed: $reason")
    }

    override fun onUnregistered(instance: String) {
        AhdPush.markPendingUnregister(applicationContext)
        AhdSyncJob.enqueue(applicationContext)
    }
}

/**
 * Expedited one-shot background sync job: uploads pending push endpoints/unregisters with
 * exponential backoff on off-VPN failure, catches up the inbox, and refreshes placed widgets.
 */
class AhdSyncJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            AhdBgGuard.enter()
            try {
                val app = applicationContext
                val endpointDone = AhdPush.flushPending(app)
                val inboxDone = if (AhdInbox.state(app) != null) AhdInbox.poll(app) else true
                AhdWidgets.refresh(app)
                jobFinished(params, !endpointDone || !inboxDone)
            } catch (error: Throwable) {
                Log.w("AHD", "AhdSyncJob failed", error)
                jobFinished(params, true)
            } finally {
                AhdBgGuard.leave()
            }
        }.start()
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean = true

    companion object {
        fun enqueue(context: Context) {
            try {
                val scheduler = context.getSystemService(JobScheduler::class.java)
                val builder = JobInfo.Builder(
                    AhdInbox.SYNC_JOB_ID,
                    ComponentName(context, AhdSyncJob::class.java),
                )
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setBackoffCriteria(15_000L, JobInfo.BACKOFF_POLICY_EXPONENTIAL)
                if (Build.VERSION.SDK_INT >= 31) {
                    builder.setExpedited(true)
                } else {
                    builder.setOverrideDeadline(5_000L)
                }
                scheduler.schedule(builder.build())
            } catch (error: Throwable) {
                Log.w("AHD", "Could not schedule AhdSyncJob", error)
            }
        }
    }
}

/** Restores channels, local reminders, inbox job, UnifiedPush registration, and widgets on boot/update. */
class AhdBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action
        if (action != Intent.ACTION_BOOT_COMPLETED && action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        val app = context.applicationContext
        val pending = goAsync()
        Thread {
            AhdBgGuard.enter()
            try {
                AhdNotifications.ensureChannels(app)
                AhdNotifications.restore(app)
                AhdInbox.restore(app)
                AhdPush.restore(app)
                AhdWidgets.schedule(app)
                AhdWidgets.renderAll(app)
                if (AhdInbox.state(app) != null) AhdSyncJob.enqueue(app)
                if (action == Intent.ACTION_MY_PACKAGE_REPLACED) AhdUpdater.afterUpdate(app)
            } catch (error: Throwable) {
                Log.w("AHD", "Boot/update restore failed", error)
            } finally {
                AhdBgGuard.leave()
                pending.finish()
            }
        }.start()
    }
}
