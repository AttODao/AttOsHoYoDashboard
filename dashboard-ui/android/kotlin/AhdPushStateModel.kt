package dev.dioxus.main

/**
 * Pure Android-free state machine and diagnostics helper for [AhdPush],
 * unit-tested directly on the JVM in `android/test/AhdPushStateModelTest.kt`.
 */
object AhdPushStateModel {
    const val REGISTER_TIMEOUT_MS = 30_000L

    const val STATUS_OFF = "off"
    const val STATUS_NO_DISTRIBUTOR = "no_distributor"
    const val STATUS_WAITING = "waiting"
    const val STATUS_REGISTERING = "registering"
    const val STATUS_ACTIVE = "active"
    const val STATUS_FAILED = "failed"

    const val STAGE_FETCHING_VAPID = "fetching_vapid"
    const val STAGE_WAITING_DISTRIBUTOR = "waiting_distributor"
    const val STAGE_UPLOADING_ENDPOINT = "uploading_endpoint"
    const val STAGE_ACTIVE = "active"
    const val STAGE_FAILED = "failed"

    data class EffectiveState(
        val status: String,
        val stage: String,
        val reason: String,
    )

    data class UploadOutcome(
        val clearPending: Boolean,
        val stopInbox: Boolean,
        val nextStatus: String?,
        val nextStage: String?,
        val nextReason: String?,
        val done: Boolean,
    )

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

    /**
     * Computes the effective status, stage, and reason shown to the UI and diagnostics card,
     * applying the 30-second registration timeout guard so unanswered distributor broadcasts
     * or stalled uploads never spin at "registering" forever.
     */
    fun evaluate(
        wanted: Boolean,
        hasDistributor: Boolean,
        deviceRegistered: Boolean,
        storedStatus: String?,
        storedStage: String?,
        storedReason: String?,
        hasPendingEndpoint: Boolean,
        registerStartedAtMs: Long,
        endpointReceivedAtMs: Long,
        nowMs: Long,
    ): EffectiveState {
        if (!wanted) return EffectiveState(STATUS_OFF, "", "")
        if (!hasDistributor) return EffectiveState(STATUS_NO_DISTRIBUTOR, "", "")
        if (!deviceRegistered) return EffectiveState(STATUS_WAITING, "", "")

        val status = storedStatus ?: STATUS_REGISTERING
        val stage = storedStage ?: ""
        val reason = storedReason ?: ""

        return when (status) {
            STATUS_ACTIVE -> EffectiveState(STATUS_ACTIVE, STAGE_ACTIVE, "")
            STATUS_FAILED -> EffectiveState(STATUS_FAILED, STAGE_FAILED, reason)
            else -> {
                if (hasPendingEndpoint) {
                    if (endpointReceivedAtMs > 0L && nowMs - endpointReceivedAtMs > REGISTER_TIMEOUT_MS) {
                        EffectiveState(STATUS_FAILED, STAGE_FAILED, reason.ifEmpty { "timeout" })
                    } else {
                        EffectiveState(STATUS_REGISTERING, STAGE_UPLOADING_ENDPOINT, reason)
                    }
                } else {
                    if (registerStartedAtMs > 0L && nowMs - registerStartedAtMs > REGISTER_TIMEOUT_MS) {
                        EffectiveState(STATUS_FAILED, STAGE_FAILED, "timeout")
                    } else {
                        EffectiveState(
                            STATUS_REGISTERING,
                            stage.ifEmpty { STAGE_WAITING_DISTRIBUTOR },
                            "",
                        )
                    }
                }
            }
        }
    }

    /**
     * Preserves an active registration during periodic sync only when both VAPID and distributor
     * are unchanged and the server did not explicitly report `registered: false`.
     */
    fun nextStatusForRegister(
        prevStatus: String?,
        prevVapid: String?,
        prevDistributor: String?,
        nextVapid: String,
        nextDistributor: String,
        serverRegistered: Boolean?,
    ): String {
        val unchanged = prevVapid == nextVapid && prevDistributor == nextDistributor
        return if (unchanged && prevStatus == STATUS_ACTIVE && serverRegistered != false) {
            STATUS_ACTIVE
        } else {
            STATUS_REGISTERING
        }
    }

    /** Maps a failed `GET /push` (when no cached VAPID exists) to a concise failure reason. */
    fun classifyVapidFetchFailure(httpStatus: Int?): String = when (httpStatus) {
        401, 403 -> "auth"
        null -> "network"
        else -> "server"
    }

    /** Maps a `PUT /push` outcome to persisted state transitions and retry scheduling. */
    fun classifyUploadOutcome(
        httpStatus: Int?,
        endpointReceivedAtMs: Long,
        nowMs: Long,
    ): UploadOutcome = when (httpStatus) {
        200, 204 -> UploadOutcome(
            clearPending = true,
            stopInbox = false,
            nextStatus = STATUS_ACTIVE,
            nextStage = STAGE_ACTIVE,
            nextReason = null,
            done = true,
        )
        400 -> UploadOutcome(
            clearPending = true,
            stopInbox = false,
            nextStatus = STATUS_FAILED,
            nextStage = STAGE_FAILED,
            nextReason = "rejected",
            done = true,
        )
        401, 403 -> UploadOutcome(
            clearPending = false,
            stopInbox = false,
            nextStatus = STATUS_FAILED,
            nextStage = STAGE_FAILED,
            nextReason = "auth",
            done = false,
        )
        404 -> UploadOutcome(
            clearPending = true,
            stopInbox = true,
            nextStatus = null,
            nextStage = null,
            nextReason = null,
            done = true,
        )
        else -> {
            val reason = if (httpStatus == null) "network" else "server"
            val stalled = endpointReceivedAtMs > 0L && nowMs - endpointReceivedAtMs > REGISTER_TIMEOUT_MS
            UploadOutcome(
                clearPending = false,
                stopInbox = false,
                nextStatus = if (stalled) STATUS_FAILED else STATUS_REGISTERING,
                nextStage = if (stalled) STAGE_FAILED else STAGE_UPLOADING_ENDPOINT,
                nextReason = reason,
                done = false,
            )
        }
    }

    /** Reconciles local registration state when a valid decrypted RFC 8291 push arrives. */
    fun reconcileOnMessage(): EffectiveState = EffectiveState(STATUS_ACTIVE, STAGE_ACTIVE, "")
}
