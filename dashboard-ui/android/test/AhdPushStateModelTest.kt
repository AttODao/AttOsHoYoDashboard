package dev.dioxus.main

import org.junit.Assert.*
import org.junit.Test

class AhdPushStateModelTest {
    @Test fun selectsDistributorWithSavedExternalPreferenceThenEmbeddedFcm() {
        val own = "cc.attodao.ahd"
        val ntfy = "io.heckel.ntfy"
        assertEquals(own, AhdPushStateModel.selectDistributor(own, listOf(own, ntfy), null, null))
        assertEquals(ntfy, AhdPushStateModel.selectDistributor(own, listOf(own, ntfy), ntfy, null))
        assertEquals(ntfy, AhdPushStateModel.selectDistributor(own, listOf(own, ntfy), null, ntfy))
        assertEquals(own, AhdPushStateModel.selectDistributor(own, listOf(own), ntfy, ntfy))
        assertEquals(ntfy, AhdPushStateModel.selectDistributor(own, listOf(ntfy), null, null))
        assertNull(AhdPushStateModel.selectDistributor(own, emptyList(), null, null))
    }

    @Test fun evaluatesWaitingAndUploadingStagesBeforeTimeout() {
        val start = 1_000_000L
        val waiting = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_WAITING_DISTRIBUTOR,
            storedReason = null,
            hasPendingEndpoint = false,
            registerStartedAtMs = start,
            endpointReceivedAtMs = 0L,
            nowMs = start + 10_000L,
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(
                AhdPushStateModel.STATUS_REGISTERING,
                AhdPushStateModel.STAGE_WAITING_DISTRIBUTOR,
                "",
            ),
            waiting,
        )

        val fetching = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_FETCHING_VAPID,
            storedReason = null,
            hasPendingEndpoint = false,
            registerStartedAtMs = start,
            endpointReceivedAtMs = 0L,
            nowMs = start + 2_000L,
        )
        assertEquals(AhdPushStateModel.STAGE_FETCHING_VAPID, fetching.stage)

        val uploading = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_UPLOADING_ENDPOINT,
            storedReason = null,
            hasPendingEndpoint = true,
            registerStartedAtMs = start,
            endpointReceivedAtMs = start + 5_000L,
            nowMs = start + 15_000L,
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(
                AhdPushStateModel.STATUS_REGISTERING,
                AhdPushStateModel.STAGE_UPLOADING_ENDPOINT,
                "",
            ),
            uploading,
        )
    }

    @Test fun transitionsRegisteringToFailedTimeoutAfterThirtySecondsWithoutEndpoint() {
        val start = 1_000_000L
        val atBoundary = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_WAITING_DISTRIBUTOR,
            storedReason = null,
            hasPendingEndpoint = false,
            registerStartedAtMs = start,
            endpointReceivedAtMs = 0L,
            nowMs = start + AhdPushStateModel.REGISTER_TIMEOUT_MS,
        )
        assertEquals(AhdPushStateModel.STATUS_REGISTERING, atBoundary.status)

        val timedOut = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_WAITING_DISTRIBUTOR,
            storedReason = null,
            hasPendingEndpoint = false,
            registerStartedAtMs = start,
            endpointReceivedAtMs = 0L,
            nowMs = start + AhdPushStateModel.REGISTER_TIMEOUT_MS + 1L,
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(
                AhdPushStateModel.STATUS_FAILED,
                AhdPushStateModel.STAGE_FAILED,
                "timeout",
            ),
            timedOut,
        )
    }

    @Test fun transitionsStalledPendingEndpointToFailedWithPreservedReason() {
        val received = 2_000_000L
        val stalledWithNetwork = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_UPLOADING_ENDPOINT,
            storedReason = "network",
            hasPendingEndpoint = true,
            registerStartedAtMs = received - 1_000L,
            endpointReceivedAtMs = received,
            nowMs = received + AhdPushStateModel.REGISTER_TIMEOUT_MS + 1L,
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(
                AhdPushStateModel.STATUS_FAILED,
                AhdPushStateModel.STAGE_FAILED,
                "network",
            ),
            stalledWithNetwork,
        )

        val stalledNoReason = AhdPushStateModel.evaluate(
            wanted = true,
            hasDistributor = true,
            deviceRegistered = true,
            storedStatus = AhdPushStateModel.STATUS_REGISTERING,
            storedStage = AhdPushStateModel.STAGE_UPLOADING_ENDPOINT,
            storedReason = null,
            hasPendingEndpoint = true,
            registerStartedAtMs = received - 1_000L,
            endpointReceivedAtMs = received,
            nowMs = received + AhdPushStateModel.REGISTER_TIMEOUT_MS + 1L,
        )
        assertEquals("timeout", stalledNoReason.reason)
    }

    @Test fun evaluatesPreconditionsAndStoredTerminalStates() {
        assertEquals(
            AhdPushStateModel.EffectiveState(AhdPushStateModel.STATUS_OFF, "", ""),
            AhdPushStateModel.evaluate(false, true, true, "failed", "failed", "auth", false, 0L, 0L, 100L),
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(AhdPushStateModel.STATUS_NO_DISTRIBUTOR, "", ""),
            AhdPushStateModel.evaluate(true, false, true, "registering", "", "", false, 0L, 0L, 100L),
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(AhdPushStateModel.STATUS_WAITING, "", ""),
            AhdPushStateModel.evaluate(true, true, false, "registering", "", "", false, 0L, 0L, 100L),
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(AhdPushStateModel.STATUS_ACTIVE, AhdPushStateModel.STAGE_ACTIVE, ""),
            AhdPushStateModel.evaluate(true, true, true, "active", "active", "stale", false, 0L, 0L, 100L),
        )
        assertEquals(
            AhdPushStateModel.EffectiveState(AhdPushStateModel.STATUS_FAILED, AhdPushStateModel.STAGE_FAILED, "auth"),
            AhdPushStateModel.evaluate(true, true, true, "failed", "failed", "auth", true, 0L, 0L, 100L),
        )
    }

    @Test fun classifiesUploadOutcomesForSuccessRejectedAuthGoneServerAndNetwork() {
        val received = 5_000_000L
        val freshNow = received + 5_000L
        val stalledNow = received + AhdPushStateModel.REGISTER_TIMEOUT_MS + 1L

        val ok204 = AhdPushStateModel.classifyUploadOutcome(204, received, freshNow)
        assertTrue(ok204.clearPending)
        assertTrue(ok204.done)
        assertEquals(AhdPushStateModel.STATUS_ACTIVE, ok204.nextStatus)
        assertEquals(AhdPushStateModel.STAGE_ACTIVE, ok204.nextStage)
        assertNull(ok204.nextReason)

        val rejected = AhdPushStateModel.classifyUploadOutcome(400, received, freshNow)
        assertTrue(rejected.clearPending)
        assertTrue(rejected.done)
        assertEquals(AhdPushStateModel.STATUS_FAILED, rejected.nextStatus)
        assertEquals("rejected", rejected.nextReason)

        for (code in listOf(401, 403)) {
            val auth = AhdPushStateModel.classifyUploadOutcome(code, received, freshNow)
            assertFalse(auth.clearPending)
            assertFalse(auth.done)
            assertEquals(AhdPushStateModel.STATUS_FAILED, auth.nextStatus)
            assertEquals(AhdPushStateModel.STAGE_FAILED, auth.nextStage)
            assertEquals("auth", auth.nextReason)
        }

        val gone = AhdPushStateModel.classifyUploadOutcome(404, received, freshNow)
        assertTrue(gone.clearPending)
        assertTrue(gone.stopInbox)
        assertTrue(gone.done)

        val serverFresh = AhdPushStateModel.classifyUploadOutcome(503, received, freshNow)
        assertFalse(serverFresh.clearPending)
        assertFalse(serverFresh.done)
        assertEquals(AhdPushStateModel.STATUS_REGISTERING, serverFresh.nextStatus)
        assertEquals(AhdPushStateModel.STAGE_UPLOADING_ENDPOINT, serverFresh.nextStage)
        assertEquals("server", serverFresh.nextReason)

        val serverStalled = AhdPushStateModel.classifyUploadOutcome(503, received, stalledNow)
        assertFalse(serverStalled.clearPending)
        assertFalse(serverStalled.done)
        assertEquals(AhdPushStateModel.STATUS_FAILED, serverStalled.nextStatus)
        assertEquals(AhdPushStateModel.STAGE_FAILED, serverStalled.nextStage)
        assertEquals("server", serverStalled.nextReason)

        val networkFresh = AhdPushStateModel.classifyUploadOutcome(null, received, freshNow)
        assertEquals(AhdPushStateModel.STATUS_REGISTERING, networkFresh.nextStatus)
        assertEquals("network", networkFresh.nextReason)

        val networkStalled = AhdPushStateModel.classifyUploadOutcome(null, received, stalledNow)
        assertEquals(AhdPushStateModel.STATUS_FAILED, networkStalled.nextStatus)
        assertEquals("network", networkStalled.nextReason)
    }

    @Test fun preservesActiveOnlyWhenUnchangedAndNotUnregisteredOnServer() {
        assertEquals(
            AhdPushStateModel.STATUS_ACTIVE,
            AhdPushStateModel.nextStatusForRegister("active", "v1", "pkg", "v1", "pkg", true),
        )
        assertEquals(
            AhdPushStateModel.STATUS_ACTIVE,
            AhdPushStateModel.nextStatusForRegister("active", "v1", "pkg", "v1", "pkg", null),
        )
        // Server lost the subscription: must re-register.
        assertEquals(
            AhdPushStateModel.STATUS_REGISTERING,
            AhdPushStateModel.nextStatusForRegister("active", "v1", "pkg", "v1", "pkg", false),
        )
        // VAPID or distributor changed: must re-register.
        assertEquals(
            AhdPushStateModel.STATUS_REGISTERING,
            AhdPushStateModel.nextStatusForRegister("active", "v1", "pkg", "v2", "pkg", true),
        )
        assertEquals(
            AhdPushStateModel.STATUS_REGISTERING,
            AhdPushStateModel.nextStatusForRegister("active", "v1", "pkg", "v1", "other", true),
        )
        // Forced reregister starts from "registering": stays registering until upload completes.
        assertEquals(
            AhdPushStateModel.STATUS_REGISTERING,
            AhdPushStateModel.nextStatusForRegister("registering", "v1", "pkg", "v1", "pkg", true),
        )
    }

    @Test fun classifiesVapidFetchFailuresAndOnMessageRecovery() {
        assertEquals("auth", AhdPushStateModel.classifyVapidFetchFailure(401))
        assertEquals("auth", AhdPushStateModel.classifyVapidFetchFailure(403))
        assertEquals("network", AhdPushStateModel.classifyVapidFetchFailure(null))
        assertEquals("server", AhdPushStateModel.classifyVapidFetchFailure(500))

        assertEquals(
            AhdPushStateModel.EffectiveState(
                AhdPushStateModel.STATUS_ACTIVE,
                AhdPushStateModel.STAGE_ACTIVE,
                "",
            ),
            AhdPushStateModel.reconcileOnMessage(),
        )
    }
}
