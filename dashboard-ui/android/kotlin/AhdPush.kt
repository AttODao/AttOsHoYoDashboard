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
import android.os.Handler
import android.os.Looper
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
 * Endpoints are persisted synchronously (`pending_endpoint`) and uploaded immediately on a
 * guarded background thread plus via [AhdSyncJob] (expedited with regular-job fallback) using
 * the device-scoped bearer token (`AhdDeviceTokenStore`, with session-cookie fallback on 401/403).
 * Encrypted RFC 8291 payloads render/dismiss synchronously inside [AhdPushService.onMessage]
 * before returning so closed or off-VPN phones show notifications immediately without polling.
 * MainActivity.kt must not reference this file (two-pass dx compile order).
 */
object AhdPush {
    private const val TAG = "AHD"
    private const val INSTANCE = "default"
    private const val TIMEOUT_NOTIFY_DELAY_MS = AhdPushStateModel.REGISTER_TIMEOUT_MS + 500L
    private val timeoutHandler by lazy { Handler(Looper.getMainLooper()) }
    private val timeoutNotify = Runnable { changed() }

    private fun prefs(context: Context) = context.getSharedPreferences("ahd_push", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, block: () -> T): T = try { block() } catch (error: Throwable) {
        Log.w(TAG, "Push operation failed: ${error.javaClass.name}: ${error.message?.take(200)}")
        fallback
    }

    init {
        // Ensure foreground polls and periodic 15-minute inbox polls also flush pending endpoints.
        AhdInbox.beforePollHook = { context -> flushPending(context) }
    }

    private fun changed() { AhdPageEvents.listener?.invoke("push") }

    private fun scheduleTimeoutCheck() {
        try {
            timeoutHandler.removeCallbacks(timeoutNotify)
            timeoutHandler.postDelayed(timeoutNotify, TIMEOUT_NOTIFY_DELAY_MS)
        } catch (error: Throwable) {
            Log.w(TAG, "Could not schedule push timeout check: ${error.javaClass.name}")
        }
    }

    private fun cancelTimeoutCheck() {
        try {
            timeoutHandler.removeCallbacks(timeoutNotify)
        } catch (error: Throwable) {
            // Ignored outside Android Looper environments.
        }
    }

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
    ): String? = AhdPushStateModel.selectDistributor(packageName, available, saved, legacySaved)

    private fun label(context: Context, packageName: String): String =
        if (packageName == context.packageName) "Google"
        else try {
            context.packageManager.getApplicationLabel(context.packageManager.getApplicationInfo(packageName, 0)).toString()
        } catch (error: Throwable) { packageName }

    private fun isWanted(context: Context): Boolean = prefs(context).getBoolean("wanted", true)

    private data class Snapshot(
        val wanted: Boolean,
        val chosen: String?,
        val deviceRegistered: Boolean,
        val hasPendingEndpoint: Boolean,
        val effective: AhdPushStateModel.EffectiveState,
        val lastPushAtMs: Long,
    )

    private fun snapshot(context: Context): Snapshot {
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
        val hasPendingEndpoint = !prefs.getString("pending_endpoint", null).isNullOrEmpty()
        val effective = AhdPushStateModel.evaluate(
            wanted = wanted,
            hasDistributor = chosen != null,
            deviceRegistered = deviceRegistered,
            storedStatus = prefs.getString("status", null),
            storedStage = prefs.getString("stage", null),
            storedReason = prefs.getString("reason", null),
            hasPendingEndpoint = hasPendingEndpoint,
            registerStartedAtMs = prefs.getLong("register_started_at", 0L),
            endpointReceivedAtMs = prefs.getLong("endpoint_received_at", 0L),
            nowMs = System.currentTimeMillis(),
        )
        return Snapshot(
            wanted = wanted,
            chosen = chosen,
            deviceRegistered = deviceRegistered,
            hasPendingEndpoint = hasPendingEndpoint,
            effective = effective,
            lastPushAtMs = prefs.getLong("last_push_at", 0L),
        )
    }

    /** {"wanted","status","stage","pending_endpoint","distributor"?,"reason"?}. */
    @JvmStatic fun state(context: Context): String = guarded("{\"wanted\":true,\"status\":\"off\"}") {
        val snap = snapshot(context)
        val json = JSONObject()
            .put("wanted", snap.wanted)
            .put("status", snap.effective.status)
            .put("stage", snap.effective.stage)
            .put("pending_endpoint", snap.hasPendingEndpoint)
        if (snap.effective.reason.isNotEmpty()) json.put("reason", snap.effective.reason)
        if (snap.chosen != null) json.put("distributor", label(context, snap.chosen))
        json.toString()
    }

    /** Push Health diagnostics payload for the Notifications/Settings UI card. */
    @JvmStatic fun diagnosticsJson(context: Context): String = guarded("{}") {
        val snap = snapshot(context)
        JSONObject()
            .put("permission_granted", AhdNotifications.permissionGranted(context))
            .put("battery_unrestricted", AhdNotifications.batteryUnrestricted(context))
            .put("device_registered", snap.deviceRegistered)
            .put("has_device_token", AhdInbox.hasDeviceToken(context))
            .put("push_wanted", snap.wanted)
            .put("push_status", snap.effective.status)
            .put("push_stage", snap.effective.stage)
            .put("push_reason", snap.effective.reason)
            .put("distributor", if (snap.chosen != null) label(context, snap.chosen) else JSONObject.NULL)
            .put("pending_endpoint", snap.hasPendingEndpoint)
            .put("last_push_at_ms", snap.lastPushAtMs)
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
        val now = System.currentTimeMillis()
        prefs(context).edit()
            .putBoolean("wanted", true)
            .putString("status", AhdPushStateModel.STATUS_REGISTERING)
            .putString("stage", AhdPushStateModel.STAGE_FETCHING_VAPID)
            .putLong("register_started_at", now)
            .remove("reason")
            .remove("pending_endpoint")
            .remove("pending_p256dh")
            .remove("pending_auth")
            .remove("endpoint_received_at")
            .remove("pending_unregister")
            .commit()
        scheduleTimeoutCheck()
        changed()
        sync(context)
    }

    /**
     * (Re-)registers with the distributor while wanted and the inbox is registered: flushes
     * any already-queued endpoint, fetches VAPID from the server (or reuses persisted VAPID
     * when offline), and registers without clobbering an active unchanged registration.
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
            setStatus(context, AhdPushStateModel.STATUS_NO_DISTRIBUTOR, "", null)
            return@guarded false
        }
        val app = context.applicationContext
        AhdBgGuard.enter()
        try {
            Thread {
                try {
                    guarded(Unit) {
                        val prefs = prefs(app)
                        if (!prefs.getString("pending_endpoint", null).isNullOrEmpty()) {
                            flushPending(app)
                        }
                        if (prefs.getString("status", null) != AhdPushStateModel.STATUS_ACTIVE &&
                            prefs.getString("pending_endpoint", null).isNullOrEmpty()
                        ) {
                            val now = System.currentTimeMillis()
                            val edit = prefs.edit()
                                .putString("status", AhdPushStateModel.STATUS_REGISTERING)
                                .putString("stage", AhdPushStateModel.STAGE_FETCHING_VAPID)
                                .remove("reason")
                            if (prefs.getLong("register_started_at", 0L) <= 0L ||
                                now - prefs.getLong("register_started_at", 0L) > AhdPushStateModel.REGISTER_TIMEOUT_MS
                            ) {
                                edit.putLong("register_started_at", now)
                            }
                            edit.commit()
                            scheduleTimeoutCheck()
                            changed()
                        }
                        val response = AhdInbox.deviceRequest(app, "GET", "/push", null)
                        val parsed = if (response != null && response.first == 200) {
                            val obj = JSONObject(response.second)
                            Pair(obj.optString("vapid_public_key", ""), obj.optBoolean("registered", false))
                        } else null
                        val vapid = parsed?.first?.takeIf { it.isNotEmpty() } ?: prefs.getString("vapid", null)
                        val serverRegistered = parsed?.second
                        if (vapid.isNullOrEmpty()) {
                            fail(app, AhdPushStateModel.classifyVapidFetchFailure(response?.first))
                        } else {
                            registerWith(app, distributor, vapid, serverRegistered)
                            if (!prefs.getString("pending_endpoint", null).isNullOrEmpty()) {
                                flushPending(app)
                            }
                        }
                    }
                } finally {
                    AhdBgGuard.leave()
                }
            }.start()
        } catch (error: Throwable) {
            AhdBgGuard.leave()
            throw error
        }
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
            registerWith(context, distributor, vapid, serverRegistered = null)
        }
    }

    @Synchronized private fun registerWith(
        context: Context,
        distributor: String,
        vapid: String,
        serverRegistered: Boolean? = null,
    ) {
        val prefs = prefs(context)
        val now = System.currentTimeMillis()
        val prevStatus = prefs.getString("status", null)
        val nextStatus = AhdPushStateModel.nextStatusForRegister(
            prevStatus = prevStatus,
            prevVapid = prefs.getString("vapid", null),
            prevDistributor = prefs.getString("distributor", null),
            nextVapid = vapid,
            nextDistributor = distributor,
            serverRegistered = serverRegistered,
        )
        val nextStage = if (nextStatus == AhdPushStateModel.STATUS_ACTIVE) {
            AhdPushStateModel.STAGE_ACTIVE
        } else {
            AhdPushStateModel.STAGE_WAITING_DISTRIBUTOR
        }
        val edit = prefs.edit()
            .putString("distributor", distributor)
            .putString("vapid", vapid)
            .putString("status", nextStatus)
            .putString("stage", nextStage)
            .remove("reason")
            .remove("pending_unregister")
        if (nextStatus == AhdPushStateModel.STATUS_REGISTERING) {
            edit.putLong("register_started_at", now)
        } else {
            edit.remove("register_started_at")
        }
        edit.commit()
        try {
            UnifiedPush.saveDistributor(context, distributor)
            UnifiedPush.register(context, INSTANCE, "AHD", vapid)
        } catch (error: Throwable) {
            Log.w(TAG, "UnifiedPush register failed: ${error.javaClass.name}")
            fail(context, "register")
            return
        }
        if (nextStatus == AhdPushStateModel.STATUS_REGISTERING) {
            scheduleTimeoutCheck()
        } else {
            cancelTimeoutCheck()
        }
        changed()
    }

    /** Ends the distributor registration when the inbox registration ends (sign-out, server change). */
    @JvmStatic fun stop(context: Context): Boolean = guarded(false) {
        cancelTimeoutCheck()
        val cleared = forgetLocal(context, keepWanted = true)
        changed()
        cleared
    }

    @Synchronized private fun forgetLocal(context: Context, keepWanted: Boolean): Boolean {
        guarded(Unit) { UnifiedPush.unregister(context, INSTANCE) }
        cancelTimeoutCheck()
        val prefs = prefs(context)
        val wanted = prefs.getBoolean("wanted", true)
        val edit = prefs.edit().clear()
        if (keepWanted) edit.putBoolean("wanted", wanted)
        return edit.commit()
    }

    fun savePendingEndpoint(context: Context, endpoint: String, p256dh: String, auth: String) {
        val now = System.currentTimeMillis()
        prefs(context).edit()
            .putString("endpoint", endpoint)
            .putString("pending_endpoint", endpoint)
            .putString("pending_p256dh", p256dh)
            .putString("pending_auth", auth)
            .putLong("endpoint_received_at", now)
            .putString("status", AhdPushStateModel.STATUS_REGISTERING)
            .putString("stage", AhdPushStateModel.STAGE_UPLOADING_ENDPOINT)
            .remove("reason")
            .remove("pending_unregister")
            .commit()
        scheduleTimeoutCheck()
        changed()
    }

    fun flushPendingAsync(context: Context) {
        val app = context.applicationContext
        AhdBgGuard.enter()
        try {
            Thread {
                try {
                    flushPending(app)
                } finally {
                    AhdBgGuard.leave()
                }
            }.start()
        } catch (error: Throwable) {
            AhdBgGuard.leave()
            Log.w(TAG, "Could not start flushPendingAsync thread: ${error.javaClass.name}")
        }
    }

    fun recordPushReceived(context: Context) {
        val reconciled = AhdPushStateModel.reconcileOnMessage()
        prefs(context).edit()
            .putLong("last_push_at", System.currentTimeMillis())
            .putString("status", reconciled.status)
            .putString("stage", reconciled.stage)
            .remove("reason")
            .remove("register_started_at")
            .commit()
        cancelTimeoutCheck()
        changed()
    }

    fun markPendingUnregister(context: Context) {
        cancelTimeoutCheck()
        prefs(context).edit()
            .remove("pending_endpoint")
            .remove("pending_p256dh")
            .remove("pending_auth")
            .remove("endpoint_received_at")
            .remove("register_started_at")
            .putBoolean("pending_unregister", true)
            .putString("status", AhdPushStateModel.STATUS_FAILED)
            .putString("stage", AhdPushStateModel.STAGE_FAILED)
            .putString("reason", "unregistered")
            .commit()
        changed()
    }

    /**
     * Uploads any queued endpoint or unregister action via the device-scoped bearer token
     * (with session-cookie fallback on 401/403). Returns true when nothing remains pending
     * (or permanent error), false when a retry should be scheduled by [AhdSyncJob].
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
            prefs.edit()
                .remove("pending_endpoint")
                .remove("pending_p256dh")
                .remove("pending_auth")
                .remove("endpoint_received_at")
                .commit()
            return@guarded true
        }
        val p256dh = prefs.getString("pending_p256dh", "") ?: ""
        val auth = prefs.getString("pending_auth", "") ?: ""
        val body = JSONObject().put("endpoint", endpoint).put("p256dh", p256dh).put("auth", auth).toString()
        val response = AhdInbox.deviceRequest(context, "PUT", "/push", body)
        Log.i(TAG, "push endpoint upload: ${response?.first ?: "unreachable"}")

        val endpointReceivedAtMs = prefs.getLong("endpoint_received_at", 0L)
        val outcome = AhdPushStateModel.classifyUploadOutcome(
            httpStatus = response?.first,
            endpointReceivedAtMs = endpointReceivedAtMs,
            nowMs = System.currentTimeMillis(),
        )
        val edit = prefs.edit()
        if (outcome.clearPending) {
            edit.remove("pending_endpoint")
                .remove("pending_p256dh")
                .remove("pending_auth")
                .remove("endpoint_received_at")
                .remove("register_started_at")
        }
        if (outcome.nextStatus != null) edit.putString("status", outcome.nextStatus)
        if (outcome.nextStage != null) edit.putString("stage", outcome.nextStage)
        if (outcome.nextReason != null) edit.putString("reason", outcome.nextReason) else edit.remove("reason")
        edit.commit()

        if (outcome.stopInbox) {
            cancelTimeoutCheck()
            AhdInbox.stop(context)
        } else if (outcome.nextStatus == AhdPushStateModel.STATUS_REGISTERING) {
            scheduleTimeoutCheck()
        } else {
            cancelTimeoutCheck()
        }
        changed()
        outcome.done
    }

    fun fail(context: Context, reason: String) {
        setStatus(context, AhdPushStateModel.STATUS_FAILED, AhdPushStateModel.STAGE_FAILED, reason)
    }

    private fun setStatus(context: Context, status: String, stage: String, reason: String?) {
        cancelTimeoutCheck()
        val edit = prefs(context).edit()
            .putString("status", status)
            .putString("stage", stage)
            .remove("register_started_at")
        if (reason != null) edit.putString("reason", reason) else edit.remove("reason")
        edit.commit()
        changed()
    }
}

class AhdPushService : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        AhdBgGuard.enter()
        try {
            val app = applicationContext
            val keys = endpoint.pubKeySet
            if (keys == null) {
                AhdPush.fail(app, "keys")
                return
            }
            Log.i("AHD", "push endpoint received")
            AhdPush.savePendingEndpoint(app, endpoint.url, keys.pubKey, keys.auth)
            AhdSyncJob.enqueue(app)
            AhdPush.flushPendingAsync(app)
        } finally {
            AhdBgGuard.leave()
        }
    }

    override fun onMessage(message: PushMessage, instance: String) {
        AhdBgGuard.enter()
        try {
            // Only messages encrypted with this installation's RFC 8291 key count.
            if (!message.decrypted) return
            val app = applicationContext
            Log.i("AHD", "push message received")
            AhdPush.recordPushReceived(app)
            val text = String(message.content, Charsets.UTF_8)
            // Render or dismiss synchronously BEFORE returning so process unbind cannot drop it.
            AhdNotifications.handleDirectPayload(app, text)
            // Enqueue expedited sync for inbox catch-up and widget refresh when reachable.
            AhdSyncJob.enqueue(app)
        } finally {
            AhdBgGuard.leave()
        }
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        AhdBgGuard.enter()
        try {
            AhdPush.fail(applicationContext, reason.name)
            Log.w("AHD", "push registration failed: $reason")
        } finally {
            AhdBgGuard.leave()
        }
    }

    override fun onUnregistered(instance: String) {
        AhdBgGuard.enter()
        try {
            val app = applicationContext
            AhdPush.markPendingUnregister(app)
            AhdSyncJob.enqueue(app)
        } finally {
            AhdBgGuard.leave()
        }
    }
}

/**
 * Expedited one-shot background sync job (with regular-job fallback on API 31+): uploads
 * pending push endpoints/unregisters with exponential backoff on off-VPN failure, catches up
 * the inbox, and refreshes placed widgets.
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
        private const val BACKOFF_MS = 30_000L

        private fun baseBuilder(context: Context): JobInfo.Builder =
            JobInfo.Builder(
                AhdInbox.SYNC_JOB_ID,
                ComponentName(context, AhdSyncJob::class.java),
            )
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setBackoffCriteria(BACKOFF_MS, JobInfo.BACKOFF_POLICY_EXPONENTIAL)

        fun enqueue(context: Context): Boolean {
            val scheduler = try {
                context.getSystemService(JobScheduler::class.java)
            } catch (error: Throwable) {
                Log.w("AHD", "JobScheduler unavailable: ${error.javaClass.name}")
                return false
            } ?: return false

            if (Build.VERSION.SDK_INT >= 31) {
                val expeditedResult = try {
                    scheduler.schedule(baseBuilder(context).setExpedited(true).build())
                } catch (error: Throwable) {
                    Log.w("AHD", "Expedited AhdSyncJob failed (${error.javaClass.name}); falling back to regular job")
                    JobScheduler.RESULT_FAILURE
                }
                if (expeditedResult == JobScheduler.RESULT_SUCCESS) return true
                Log.w("AHD", "Expedited AhdSyncJob returned $expeditedResult; falling back to regular job")
            }

            return try {
                val regular = baseBuilder(context)
                if (Build.VERSION.SDK_INT < 31) {
                    regular.setOverrideDeadline(5_000L)
                }
                val result = scheduler.schedule(regular.build())
                if (result != JobScheduler.RESULT_SUCCESS) {
                    Log.w("AHD", "Regular AhdSyncJob schedule returned $result")
                }
                result == JobScheduler.RESULT_SUCCESS
            } catch (error: Throwable) {
                Log.w("AHD", "Could not schedule regular AhdSyncJob: ${error.javaClass.name}")
                false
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
