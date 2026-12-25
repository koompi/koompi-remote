package exact.local.remote

import android.app.Activity
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import exact.android.ExactModule
import exact.android.ExactModuleContext
import exact.android.ExactNativeFactory
import java.io.File
import java.util.UUID

fun exactModule(context: ExactModuleContext): ExactModule = object : ExactModule(context) {
    override val views = mapOf(
        "remote-screen" to ExactNativeFactory { owner, props, events ->
            RemoteScreen(owner.androidContext, events).apply { setProps(props) }
        },
        "remote-pad" to ExactNativeFactory { owner, props, events ->
            RemotePad(owner.androidContext, events).apply { setProps(props) }
        },
    )
}

private val ExactModuleContext.app: Context get() = checkNotNull(androidContext).applicationContext

suspend fun remoteState(context: ExactModuleContext, emit: suspend (RemoteState) -> Unit): RemoteState =
    Core.states(context.app, emit)

suspend fun connect(context: ExactModuleContext, address: String, password: String): String =
    Core.call(context.app, "connect", "address" to address, "password" to password)

suspend fun reconnect(context: ExactModuleContext): String = Core.call(context.app, "reconnect")

suspend fun trustNewKey(context: ExactModuleContext): String = Core.call(context.app, "trustNewKey")

suspend fun submitPassword(context: ExactModuleContext, password: String): String =
    Core.call(context.app, "submitPassword", "password" to password)

suspend fun disconnect(context: ExactModuleContext): String = Core.call(context.app, "disconnect")

suspend fun sendChat(context: ExactModuleContext, text: String): String =
    Core.call(context.app, "sendChat", "text" to text)

suspend fun readChat(context: ExactModuleContext): String = Core.call(context.app, "readChat")

suspend fun selectDisplay(context: ExactModuleContext, index: Long): String =
    Core.call(context.app, "selectDisplay", "index" to index)

suspend fun pressKeys(context: ExactModuleContext, keys: String): String =
    Core.call(context.app, "pressKeys", "keys" to keys)

suspend fun sendClipboard(context: ExactModuleContext): String {
    val clip = context.app.getSystemService(ClipboardManager::class.java).primaryClip
    val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context.app)
    return Core.call(context.app, "sendClipboard", "text" to (text?.toString() ?: ""))
}

suspend fun cancelTransfer(context: ExactModuleContext, id: Long): String =
    Core.call(context.app, "cancelTransfer", "id" to id)

suspend fun saveDevice(context: ExactModuleContext, address: String, name: String, favorite: Boolean): String =
    Core.call(context.app, "saveDevice", "address" to address, "name" to name, "favorite" to favorite)

suspend fun removeDevice(context: ExactModuleContext, address: String): String =
    Core.call(context.app, "removeDevice", "address" to address)

suspend fun setLanguage(context: ExactModuleContext, language: String): String =
    Core.call(context.app, "setLanguage", "language" to language)

suspend fun setDeviceName(context: ExactModuleContext, name: String): String =
    Core.call(context.app, "setDeviceName", "name" to name)

suspend fun setServer(context: ExactModuleContext, server: String): String =
    Core.call(context.app, "setServer", "server" to server)

suspend fun setClipboardSync(context: ExactModuleContext, on: Boolean): String =
    Core.call(context.app, "setClipboardSync", "on" to on)

suspend fun setTrackpad(context: ExactModuleContext, on: Boolean): String =
    Core.call(context.app, "setTrackpad", "on" to on)

suspend fun setQuality(context: ExactModuleContext, quality: String): String =
    Core.call(context.app, "setQuality", "quality" to quality)

suspend fun sendFiles(context: ExactModuleContext): String {
    val app = context.app
    val pick = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
    val picked = context.present(pick)
    val data = picked.data
    if (picked.resultCode != Activity.RESULT_OK || data == null) return "cancelled"
    val clip = data.clipData
    val files = if (clip != null) List(clip.itemCount) { clip.getItemAt(it).uri } else listOfNotNull(data.data)
    // The core reads plain files, and the permission to read these ends with the app.
    val copies = Core.background {
        val folder = File(Core.outgoing(app), UUID.randomUUID().toString()).apply { mkdirs() }
        files.mapNotNull { runCatching { copyIn(app, it, folder).path }.getOrNull() }
    }
    if (copies.isEmpty()) return "no_file"
    return Core.call(app, "sendFiles", "paths" to copies)
}

private fun copyIn(app: Context, uri: Uri, folder: File): File {
    val named = app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { if (it.moveToFirst()) it.getString(0) else null }
    // The name comes from another app: never let it leave the folder.
    val name = named?.let { File(it).name }?.takeUnless { it.isBlank() || it == "." || it == ".." } ?: "file"
    val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
    val target = generateSequence(0) { it + 1 }
        .map { File(folder, if (it == 0) name else "${name.substring(0, dot)} ($it)${name.substring(dot)}") }
        .first { !it.exists() }
    checkNotNull(app.contentResolver.openInputStream(uri)).use { from -> target.outputStream().use(from::copyTo) }
    return target
}

suspend fun saveFile(context: ExactModuleContext, id: Long): String {
    val app = context.app
    val reply = Core.reply(app, "receivedFile", "id" to id)
    reply.optString("error").takeIf { it.isNotEmpty() }?.let { return it }
    val file = File(reply.getString("ok"))
    val create = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
        .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, file.name)
    val chosen = context.present(create)
    val target = chosen.data?.data
    if (chosen.resultCode != Activity.RESULT_OK || target == null) return "cancelled"
    return Core.background {
        runCatching {
            checkNotNull(app.contentResolver.openOutputStream(target, "wt")).use { to ->
                file.inputStream().use { it.copyTo(to) }
            }
            ""
        }.getOrDefault("not_saved")
    }
}
