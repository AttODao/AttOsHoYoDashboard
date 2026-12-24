package dev.dioxus.main

import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.widget.RemoteViews
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

object AhdWidgets {
    const val JOB_ID = 0x41484432
    private fun prefs(context: Context) = context.getSharedPreferences("ahd_widgets", Context.MODE_PRIVATE)
    private inline fun <T> guarded(fallback: T, operation: () -> T): T = try { operation() } catch (error: Exception) {
        Log.w("AHD", "Home widget operation failed", error)
        fallback
    }

    @Synchronized @JvmStatic fun publish(context: Context, origin: String, json: String): Boolean = guarded(false) {
        val payload = JSONObject(json)
        val preferences = prefs(context)
        val edit = preferences.edit().putString("origin", origin).putString("agent", payload.optString("agent"))
        var needsRefresh = false
        for (game in WidgetGame.entries) {
            val entry = payload.optJSONObject("games")?.optJSONObject(game.key)
            val account = entry?.takeUnless { it.isNull("account") }?.optString("account")
            val status = entry?.optJSONObject("status")
            val key = "game.${game.key}"
            val previous = guarded(JSONObject()) { JSONObject(preferences.getString(key, null) ?: "{}") }
            val record = if (account == null) storedRecord("no_account", null, null, false)
            else if (status != null) storedRecord("ready", account, status, false)
            else {
                needsRefresh = true
                if (previous.optString("account") == account) previous.toString()
                else storedRecord("ready", account, null, false)
            }
            edit.putString(key, record)
        }
        if (!edit.commit()) return@guarded false
        schedule(context)
        renderAll(context)
        if (needsRefresh) {
            val app = context.applicationContext
            Thread { refresh(app) }.start()
        }
        true
    }

    @Synchronized @JvmStatic fun signOut(context: Context): Boolean = guarded(false) {
        val committed = prefs(context).edit().clear().commit()
        context.getSystemService(JobScheduler::class.java).cancel(JOB_ID)
        renderAll(context)
        committed
    }

    @JvmStatic fun state(context: Context, game: WidgetGame): WidgetState = guarded(WidgetState.SignedOut as WidgetState) {
        widgetStateFromStored(game, prefs(context).getString("game.${game.key}", null))
    }

    @Synchronized @JvmStatic fun refresh(context: Context): Boolean = guarded(false) {
        val preferences = prefs(context)
        val origin = preferences.getString("origin", null) ?: return@guarded true
        var ok = true
        for (game in WidgetGame.entries) {
            val key = "game.${game.key}"
            val record = JSONObject(preferences.getString(key, null) ?: "{}")
            if (record.isNull("account")) continue
            val account = record.getString("account")
            var connection: HttpURLConnection? = null
            val fetched = guarded(false) {
                val auth = AhdInbox.authHeader(context)
                if (auth == null) {
                    signOut(context)
                    return@guarded false
                }
                val request = URL("$origin/api/v1/game-accounts/${URLEncoder.encode(account, "UTF-8")}/status").openConnection() as HttpURLConnection
                connection = request
                request.instanceFollowRedirects = false
                request.connectTimeout = 15000
                request.readTimeout = 15000
                request.setRequestProperty("Accept", "application/json")
                if (auth.first == "Cookie") request.setRequestProperty("Origin", origin)
                request.setRequestProperty(auth.first, auth.second)
                request.setRequestProperty("User-Agent", preferences.getString("agent", ""))
                when (request.responseCode) {
                    200 -> {
                        val status = request.inputStream.bufferedReader().use { JSONObject(it.readText()) }
                        if (status.optString("game_kind") == game.key) {
                            preferences.edit().putString(key, storedRecord("ready", account, status, false)).commit()
                        } else false
                    }
                    401 -> {
                        // Only sign widgets out when session-cookie auth fails; a revoked device
                        // token leaves the UI to re-mint on next foreground visit.
                        if (auth.first == "Cookie") signOut(context)
                        false
                    }
                    else -> false
                }
            }
            connection?.disconnect()
            // A 401/no cookie cleared the complete store. Never resurrect that account.
            if (!preferences.contains("origin")) return@guarded false
            if (!fetched) {
                ok = false
                record.put("failed", true)
                preferences.edit().putString(key, record.toString()).commit()
            }
        }
        renderAll(context)
        ok
    }

    @JvmStatic fun schedule(context: Context) { guarded(Unit) {
        if (!prefs(context).contains("origin")) return@guarded
        val scheduler = context.getSystemService(JobScheduler::class.java)
        if (scheduler.getPendingJob(JOB_ID) == null) scheduler.schedule(
            JobInfo.Builder(JOB_ID, ComponentName(context, AhdWidgetJob::class.java))
                .setPeriodic(30 * 60 * 1000L).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPersisted(true).build()
        )
    } }

    @JvmStatic fun renderAll(context: Context) { guarded(Unit) {
        val manager = AppWidgetManager.getInstance(context)
        for (provider in listOf(GenshinWidget(), StarRailWidget())) {
            val ids = manager.getAppWidgetIds(ComponentName(context, provider.javaClass))
            if (ids.isNotEmpty()) provider.updateWidgets(context, manager, ids)
        }
    } }
}

class AhdWidgetJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            AhdBgGuard.enter()
            try {
                jobFinished(params, !AhdWidgets.refresh(applicationContext))
            } finally {
                AhdBgGuard.leave()
            }
        }.start()
        return true
    }
    override fun onStopJob(params: JobParameters): Boolean = true
}

/** Shared state, tap target (the dashboard tab of [game], navigation.rs target_game) and periodic refresh; game widgets override render only. */
abstract class AhdGameWidget(val game: WidgetGame) : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = updateWidgets(context, manager, ids)
    // Resizing changes the size the layout is chosen for (render with options).
    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) =
        updateWidgets(context, manager, intArrayOf(id))
    // Texts set from code (values, times) follow a system locale change (the app language when
    // nothing is saved, AhdLocale) only when drawn again (receiver intent-filter in
    // AndroidManifest.application.xml).
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_LOCALE_CHANGED) AhdWidgets.renderAll(context) else super.onReceive(context, intent)
    }
    override fun onEnabled(context: Context) {
        AhdWidgets.schedule(context)
        val app = context.applicationContext
        Thread { AhdWidgets.refresh(app) }.start()
    }
    fun updateWidgets(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val now = System.currentTimeMillis()
        val state = AhdWidgets.state(context, game)
        // Texts follow the app's language, not only the system locale (AhdLocale).
        val localized = AhdLocale.localized(context)
        for (id in ids) {
            val views = render(localized, state, now, manager.getAppWidgetOptions(id))
            views.setOnClickPendingIntent(rootId(context), openApp(context))
            manager.updateAppWidget(id, views)
        }
    }
    open fun render(context: Context, state: WidgetState, nowMs: Long): RemoteViews = placeholder(context)
    /** Size-aware variant: [options] holds the AppWidgetManager.OPTION_APPWIDGET_* sizes in dp. */
    open fun render(context: Context, state: WidgetState, nowMs: Long, options: Bundle): RemoteViews = render(context, state, nowMs)
    protected fun rootId(context: Context): Int = context.resources.getIdentifier("ahd_widget_root", "id", context.packageName)
    /** A broken resource must not crash the app process from a broadcast receiver: draw the fallback instead. */
    protected fun guarded(context: Context, draw: () -> RemoteViews): RemoteViews = try { draw() } catch (error: Exception) {
        Log.w("AHD", "${game.key} widget render failed", error)
        placeholder(context)
    }
    /** The widget's own layout with only "could not load" in it, without going through the game's drawing code. */
    protected fun placeholder(context: Context): RemoteViews {
        fun id(name: String, type: String) = context.resources.getIdentifier(name, type, context.packageName)
        val views = RemoteViews(context.packageName, id("ahd_widget_${game.key}", "layout"))
        val text = id("ahd_widget_unavailable", "string")
        views.setTextViewText(id("ahd_widget_status", "id"), if (text == 0) "Could not load the status. Open AHD to retry." else context.getString(text))
        return views
    }
    // Opens the dashboard on this game's tab (Rust: app/navigation.rs target_game).
    protected fun openApp(context: Context): PendingIntent = PendingIntent.getActivity(context, 0x4157 + game.ordinal,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(AhdNotifications.EXTRA_OPEN, widgetOpenTarget(game)), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
}
