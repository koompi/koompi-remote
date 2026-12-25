package exact.local.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.ExecutorService
import kotlin.coroutines.suspendCoroutine
import org.json.JSONArray
import org.json.JSONObject

/**
 * The Rust core in this process.
 *
 * Exact runs all calls of an app's modules on one thread, so nothing here may
 * block it: waiting happens on [states], work on [commands].
 */
internal object Core {
    private const val TAG = "KoompiRemote"
    private val states = thread("kr-state")
    private val commands = thread("kr-commands")
    private var started: Boolean? = null

    private fun thread(name: String): ExecutorService =
        Executors.newSingleThreadExecutor { Thread(it, name).apply { isDaemon = true } }

    private suspend fun <T> ExecutorService.run(work: () -> T): T =
        suspendCoroutine { done -> execute { done.resumeWith(runCatching(work)) } }

    /** Copies of picked files, kept only while they're being sent. */
    fun outgoing(context: Context) = File(context.cacheDir, "outgoing")

    /** Starts the core once per process. False if it can't be loaded. */
    @Synchronized
    private fun start(context: Context): Boolean = started ?: runCatching {
        load(context)
        outgoing(context).deleteRecursively()
        // Not backed up: the folder holds this device's identity. Restored onto
        // a second device, both would answer to one ID.
        val data = File(context.noBackupFilesDir, "remote").apply { mkdirs() }
        // Received files can be saved during their session only.
        val received = File(context.cacheDir, "received").apply { deleteRecursively(); mkdirs() }
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        val config = JSONObject()
            .put("dataDir", data.path)
            .put("receivedDir", received.path)
            .put("deviceName", deviceName(context))
            .put("os", "Android ${Build.VERSION.RELEASE}")
            .put("version", info.versionName ?: "")
        KrCore.start(config.toString()).also { if (it) resumeWithApp(context) }
    }.onFailure { Log.e(TAG, "The core didn't start", it) }.getOrDefault(false).also { started = it }

    /** A frozen app misses that its connection broke: the core checks when the app is back. */
    private fun resumeWithApp(context: Context) {
        val app = context.applicationContext as Application
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) = commands.execute { KrCore.call("resume", "{}") }
            override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
            override fun onActivityResumed(activity: Activity) = Unit
            override fun onActivityPaused(activity: Activity) = Unit
            override fun onActivityStopped(activity: Activity) = Unit
            override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
            override fun onActivityDestroyed(activity: Activity) = Unit
        })
    }

    private fun deviceName(context: Context): String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() }
            ?: Build.MODEL

    /**
     * Exact packages no native library but its own, so the core travels as a raw
     * resource (native/build.sh) and is unpacked at each start, into a folder
     * the system empties when the app is updated. Read-only before the first
     * byte is written, as Android asks of code that is loaded from a file.
     */
    @SuppressLint("UnsafeDynamicallyLoadedCode")
    private fun load(context: Context) {
        val library = File(context.codeCacheDir, "libkr_mobile.so")
        library.delete()
        context.resources.openRawResource(org.koompi.remote.core.R.raw.kr_core).use { packed ->
            FileOutputStream(library).use { out ->
                check(library.setReadOnly()) { "can't protect $library" }
                packed.copyTo(out)
            }
        }
        System.load(library.path)
    }

    /** Runs a command. Answers "" or the reason it was refused. */
    suspend fun call(context: Context, name: String, vararg args: Pair<String, Any>): String =
        reply(context, name, *args).optString("error")

    suspend fun reply(context: Context, name: String, vararg args: Pair<String, Any>): JSONObject = commands.run {
        if (!start(context)) return@run JSONObject().put("error", "not_started")
        val body = JSONObject()
        for ((key, value) in args) body.put(key, if (value is List<*>) JSONArray(value) else value)
        runCatching { JSONObject(checkNotNull(KrCore.call(name, body.toString()))) }
            .getOrElse { JSONObject().put("error", "other") }
    }

    /** Runs file work off the thread all modules share. */
    suspend fun <T> background(work: () -> T): T = commands.run(work)

    /** Every new state, until the app's session ends: then [emit] throws. */
    suspend fun states(context: Context, emit: suspend (RemoteState) -> Unit): Nothing {
        check(states.run { start(context) }) { "The core didn't start" }
        var seen = 0L
        while (true) {
            val state = states.run {
                KrCore.takeClipboard()?.let { copied -> copy(context, copied) }
                KrCore.nextState(500, seen)?.let { state(JSONObject(it)) }
            } ?: continue
            seen = state.revision
            emit(state)
        }
    }

    private fun copy(context: Context, text: String) = Handler(Looper.getMainLooper()).post {
        context.getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText("KOOMPI Remote", text))
    }
}

private fun <T> JSONObject.list(key: String, read: (JSONObject) -> T): List<T> =
    getJSONArray(key).let { all -> List(all.length()) { read(all.getJSONObject(it)) } }

// The records are generated from module.contract, with their fields sorted by
// name; naming them here keeps that order from mattering.

private fun state(o: JSONObject) = RemoteState(
    revision = o.getLong("revision"),
    network = o.getString("network"),
    server = o.getString("server"),
    defaultServer = o.getBoolean("defaultServer"),
    deviceName = o.getString("deviceName"),
    language = o.getString("language"),
    clipboardSync = o.getBoolean("clipboardSync"),
    trackpad = o.getBoolean("trackpad"),
    quality = o.getString("quality"),
    fingerprint = o.getString("fingerprint"),
    version = o.getString("version"),
    devices = o.list("devices", ::device),
    session = o.optJSONObject("session")?.let(::session),
)

private fun device(o: JSONObject) = RemoteDevice(
    peerId = o.getString("peerId"),
    address = o.getString("address"),
    name = o.getString("name"),
    os = o.getString("os"),
    saved = o.getBoolean("saved"),
    favorite = o.getBoolean("favorite"),
    lastConnectedMs = o.getDouble("lastConnectedMs"),
)

private fun session(o: JSONObject) = RemoteSession(
    id = o.getString("id"),
    peerId = o.getString("peerId"),
    address = o.getString("address"),
    name = o.getString("name"),
    os = o.getString("os"),
    state = o.getString("state"),
    reason = o.getString("reason"),
    attemptsLeft = o.getLong("attemptsLeft"),
    fingerprint = o.getString("fingerprint"),
    canControl = o.getBoolean("canControl"),
    canClipboard = o.getBoolean("canClipboard"),
    canFiles = o.getBoolean("canFiles"),
    displays = o.list("displays") {
        RemoteDisplay(
            index = it.getLong("index"),
            name = it.getString("name"),
            width = it.getLong("width"),
            height = it.getLong("height"),
            primary = it.getBoolean("primary"),
        )
    },
    activeDisplay = o.getLong("activeDisplay"),
    fps = o.getLong("fps"),
    kbps = o.getLong("kbps"),
    latencyMs = o.getLong("latencyMs"),
    messages = o.list("messages") {
        RemoteMessage(
            id = it.getLong("id"),
            fromMe = it.getBoolean("fromMe"),
            text = it.getString("text"),
            sentMs = it.getDouble("sentMs"),
        )
    },
    unread = o.getLong("unread"),
    transfers = o.list("transfers") {
        RemoteTransfer(
            id = it.getLong("id"),
            name = it.getString("name"),
            sending = it.getBoolean("sending"),
            size = it.getDouble("size"),
            done = it.getDouble("done"),
            state = it.getString("state"),
            reason = it.getString("reason"),
        )
    },
)
