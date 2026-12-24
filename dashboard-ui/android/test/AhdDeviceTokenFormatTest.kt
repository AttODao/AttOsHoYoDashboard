package dev.dioxus.main

import javax.crypto.AEADBadTagException
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import org.junit.Assert.*
import org.junit.Test

class AhdDeviceTokenFormatTest {
    private fun key(): SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    private val sample = "ahdd_ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-abc"

    @Test fun sealsAndOpensDeviceTokenWithoutPlaintextLeak() {
        val key = key()
        val sealed = AhdDeviceTokenFormat.seal(key, sample)
        assertEquals(sample, AhdDeviceTokenFormat.open(key, sealed))
        assertFalse(String(sealed, Charsets.ISO_8859_1).contains("ABCDEFG"))
        assertArrayEquals("AHDT".toByteArray(), sealed.copyOfRange(0, 4))
        assertEquals(1.toByte(), sealed[4])
        assertFalse(sealed.contentEquals(AhdDeviceTokenFormat.seal(key, sample)))
    }

    @Test fun validatesTokenShape() {
        assertEquals(sample, AhdDeviceTokenFormat.normalize("  $sample  "))
        assertNull(AhdDeviceTokenFormat.normalize(""))
        assertNull(AhdDeviceTokenFormat.normalize("ahd_wrong_prefix_012345678901234567890123456789"))
        assertNull(AhdDeviceTokenFormat.normalize("ahdd_short"))
        assertNull(AhdDeviceTokenFormat.normalize("ahdd_${"a".repeat(40)}!"))
    }

    @Test fun distinguishesPermanentFromTransientKeystoreErrors() {
        val sealed = AhdDeviceTokenFormat.seal(key(), sample)
        val wrongKey = runCatching { AhdDeviceTokenFormat.open(key(), sealed) }.exceptionOrNull()
        assertTrue(wrongKey is AEADBadTagException)
        assertTrue(AhdDeviceTokenFormat.isPermanent(wrongKey!!))
        val malformed = runCatching { AhdDeviceTokenFormat.open(key(), "bad".toByteArray()) }.exceptionOrNull()
        assertTrue(malformed is AhdDeviceTokenFormat.Malformed)
        assertTrue(AhdDeviceTokenFormat.isPermanent(malformed!!))
        // Transient Keystore busy/IO errors are NEVER permanent (token is kept).
        assertFalse(AhdDeviceTokenFormat.isPermanent(java.security.InvalidKeyException("busy")))
        assertFalse(AhdDeviceTokenFormat.isPermanent(java.security.ProviderException("Keystore unavailable")))
        assertFalse(AhdDeviceTokenFormat.isPermanent(java.io.IOException("transient")))
    }

    @Test fun selectsSavedExternalDistributorElseEmbeddedFcm() {
        val own = "cc.attodao.ahd"
        val ntfy = "io.heckel.ntfy"
        // Fresh install prefers embedded FCM over external.
        assertEquals(own, AhdPush.selectDistributor(own, listOf(own, ntfy), null, null))
        // Explicit saved external distributor is preserved.
        assertEquals(ntfy, AhdPush.selectDistributor(own, listOf(own, ntfy), ntfy, null))
        assertEquals(ntfy, AhdPush.selectDistributor(own, listOf(own, ntfy), null, ntfy))
        // Uninstalled saved external distributor falls back to embedded FCM.
        assertEquals(own, AhdPush.selectDistributor(own, listOf(own), ntfy, ntfy))
        // External-only device without embedded falls back to external.
        assertEquals(ntfy, AhdPush.selectDistributor(own, listOf(ntfy), null, null))
        assertNull(AhdPush.selectDistributor(own, emptyList(), null, null))
    }

    @Test fun mapsNotificationKindsToSemanticChannels() {
        for (kind in listOf(
            "resource_near_cap",
            "resource_full",
            "expeditions_done",
            "transformer_ready",
            "daily_unfinished",
            "weekly_unfinished",
            "realm_currency_full",
        )) {
            assertEquals(AhdNotifications.CHANNEL_GAME, AhdNotifications.channelForKind(kind))
        }
        for (kind in listOf(
            "reward_failed",
            "reward_claimed",
            "cookie_invalid",
            "signed_in",
            "sign_in_failed",
            "code_available",
            "code_redeemed",
            "code_action_required",
            "test",
        )) {
            assertEquals(AhdNotifications.CHANNEL_ACCOUNT, AhdNotifications.channelForKind(kind))
        }
    }
}
