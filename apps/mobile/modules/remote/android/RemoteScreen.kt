package exact.local.remote

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.os.Build
import android.os.SystemClock
import android.text.InputType
import android.view.Choreographer
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import exact.android.ExactNativeEvents
import exact.android.ExactNativeInstance
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import org.json.JSONObject

/**
 * The remote computer's screen. The core decides where the picture sits and
 * what touches mean (crates/kr-mobile/src/touch.rs); this draws and forwards.
 */
internal class RemoteScreen(context: Context, events: ExactNativeEvents) : ExactNativeInstance(events) {
    override val view = ScreenView(context).apply {
        onTap = { events.event("tapped") }
        onKeyboardClosed = { events.event("keyboardClosed") }
        onModifiersUsed = { events.event("modifiersUsed") }
    }

    private var keyboard = false
    private var fit: String? = null

    override fun setProps(props: Map<String, String>) {
        view.modifiers = props.getValue("modifiers")
        view.contentDescription = props.getValue("label")
        view.control = props.getValue("control").toBooleanStrict()
        // Only a change counts: the view may have closed the keyboard since.
        val wanted = props.getValue("keyboard").toBooleanStrict()
        if (wanted != keyboard) view.showKeyboard(wanted)
        keyboard = wanted
        if (fit != null && fit != props["fit"]) KrCore.showAll()
        fit = props["fit"]
    }

    override fun destroy() = view.stop()
}

/** The trackpad below the picture. */
internal class RemotePad(context: Context, events: ExactNativeEvents) : ExactNativeInstance(events) {
    override val view = PadView(context)

    override fun setProps(props: Map<String, String>) {
        view.contentDescription = props.getValue("label")
    }

    override fun destroy() = view.leave()
}

/** Hands touches to the core, in dp. */
private fun forward(view: View, event: MotionEvent, to: (Double, Float, Float, Int, Long) -> Unit): Boolean {
    val time = event.eventTime.toDouble()
    val density = view.resources.displayMetrics.density
    fun send(phase: Int, pointer: Int) =
        to(time, event.getX(pointer) / density, event.getY(pointer) / density, phase, event.getPointerId(pointer).toLong())
    when (event.actionMasked) {
        MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
            view.parent?.requestDisallowInterceptTouchEvent(true)
            send(0, event.actionIndex)
        }
        MotionEvent.ACTION_MOVE -> for (pointer in 0 until event.pointerCount) send(1, pointer)
        MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> send(2, event.actionIndex)
        MotionEvent.ACTION_CANCEL -> send(3, 0)
        else -> return false
    }
    return true
}

internal class PadView(context: Context) : View(context) {
    private val density = resources.displayMetrics.density
    private val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.argb(33, 255, 255, 255) }

    /** A dot every 18 dp says "surface" without drawing attention. */
    override fun onDraw(canvas: Canvas) {
        val step = 18 * density
        var y = step / 2
        while (y < height) {
            var x = step / 2
            while (x < width) {
                canvas.drawCircle(x, y, density, dot)
                x += step
            }
            y += step
        }
    }

    override fun onTouchEvent(event: MotionEvent) = forward(this, event, KrCore::pad) || super.onTouchEvent(event)

    override fun onDetachedFromWindow() {
        leave()
        super.onDetachedFromWindow()
    }

    /** A drag must not go on when the pad goes away. */
    fun leave() = KrCore.pad(SystemClock.uptimeMillis().toDouble(), 0f, 0f, 3, 0)
}

/** Pixels per tile side: `TILE` in crates/kr-mobile/src/video.rs. */
private const val TILE = 512

internal class ScreenView(context: Context) : View(context), Choreographer.FrameCallback {
    var onTap: () -> Unit = {}
    var onKeyboardClosed: () -> Unit = {}
    var onModifiersUsed: () -> Unit = {}
    var modifiers = ""
    var control = false
        set(value) {
            if (field == value) return
            field = value
            if (value) requestFocus() else showKeyboard(false)
        }

    private class Tile(val x: Int, val y: Int, val width: Int, val height: Int) {
        var bitmap: Bitmap? = null
        var seen = 0L
    }

    private class Fresh(val index: Int, val version: Long, val bitmap: Bitmap)

    /** Bitmaps no longer shown, and the frame in which they were replaced. */
    private class Spare(val bitmap: Bitmap, val frame: Long)

    private val density = resources.displayMetrics.density
    private val sizes = LongArray(7)
    private val place = FloatArray(6)
    private val drawn = FloatArray(6)
    private var live = false
    private var epoch = -1L
    private var width = 0
    private var height = 0
    private var generation = 0L
    private var holds = 0L
    private var taps = 0L
    private var clicks = 0L
    private var tiles = emptyList<Tile>()
    private val spares = ArrayDeque<Spare>()
    private var frame = 0L
    private var loading = false
    private var running = false
    private val loader = Executors.newSingleThreadExecutor { Thread(it, "kr-tiles").apply { isDaemon = true } }
    private val pixels = ByteBuffer.allocateDirect(TILE * TILE * 4)
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val pointerFill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.WHITE }
    private val pointerEdge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.BLACK
        style = Paint.Style.STROKE
        strokeWidth = density
        strokeJoin = Paint.Join.ROUND
    }

    /** The usual arrow, 12 by 19 dp, its tip at the origin. */
    private val pointer = Path().apply {
        moveTo(0f, 0f)
        for ((x, y) in listOf(0f to 16.5f, 3.8f to 13f, 6.3f to 18.8f, 8.8f to 17.7f, 6.4f to 12.1f, 11.6f to 12.1f)) {
            lineTo(x * density, y * density)
        }
        close()
    }

    private var typing = false
    private var keyboardSeen = false

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        defaultFocusHighlightEnabled = false
        keepScreenOn = true
    }

    // ---------------------------------------------------------------- drawing

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (control) requestFocus()
        run()
    }

    override fun onDetachedFromWindow() {
        stop()
        super.onDetachedFromWindow()
    }

    override fun onWindowFocusChanged(focused: Boolean) {
        super.onWindowFocusChanged(focused)
        if (!focused) leave() else if (hasFocus() && !typing) closeKeyboard()
    }

    private fun run() {
        if (running) return
        running = true
        Choreographer.getInstance().postFrameCallback(this)
    }

    fun stop() {
        if (!running) return
        running = false
        Choreographer.getInstance().removeFrameCallback(this)
        leave()
    }

    override fun doFrame(time: Long) {
        if (!running) return
        Choreographer.getInstance().postFrameCallback(this)
        frame++
        watchKeyboard()
        val now = SystemClock.uptimeMillis().toDouble()
        val shown = KrCore.frame(now, getWidth() / density, getHeight() / density, place, sizes) && sizes[1] > 0
        if (shown) {
            if (sizes[0] != epoch || sizes[1].toInt() != width || sizes[2].toInt() != height) rebuild()
            // A new session starts the counters over: only growth counts.
            if (sizes[4] > holds) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            if (sizes[6] > clicks) performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            if (sizes[5] > taps) onTap()
            holds = sizes[4]
            taps = sizes[5]
            clicks = sizes[6]
            if (sizes[3] != generation && !loading) load(sizes[3])
        }
        if (shown != live || !place.contentEquals(drawn)) {
            live = shown
            place.copyInto(drawn)
            invalidate()
        }
    }

    /** Another session or display: new tiles. */
    private fun rebuild() {
        epoch = sizes[0]
        width = sizes[1].toInt()
        height = sizes[2].toInt()
        generation = 0
        val columns = (width + TILE - 1) / TILE
        val rows = (height + TILE - 1) / TILE
        spares.clear()
        tiles = List(columns * rows) {
            val (x, y) = it % columns * TILE to it / columns * TILE
            Tile(x, y, minOf(TILE, width - x), minOf(TILE, height - y))
        }
    }

    /** Copies the changed tiles off the main thread, then shows them together. */
    private fun load(target: Long) {
        loading = true
        val all = tiles
        val session = epoch.toInt()
        val seen = LongArray(all.size) { all[it].seen }
        // The renderer may still read a bitmap for a frame or two after it was replaced.
        val free = ArrayList<Bitmap>()
        while (spares.isNotEmpty() && spares.first().frame < frame - 3) free += spares.removeFirst().bitmap
        loader.execute {
            val fresh = ArrayList<Fresh>()
            for ((index, tile) in all.withIndex()) {
                pixels.clear()
                pixels.limit(tile.width * tile.height * 4)
                val version = KrCore.screenTile(session, index, seen[index], pixels)
                if (version == 0L) continue
                val reuse = free.indexOfFirst { it.width == tile.width && it.height == tile.height }
                val bitmap = if (reuse >= 0) free.removeAt(reuse) else {
                    Bitmap.createBitmap(tile.width, tile.height, Bitmap.Config.ARGB_8888).apply {
                        setHasAlpha(false)
                        // A big screen on a small one: average pixels instead of skipping them.
                        setHasMipMap(true)
                    }
                }
                pixels.rewind()
                bitmap.copyPixelsFromBuffer(pixels)
                fresh += Fresh(index, version, bitmap)
            }
            post {
                loading = false
                if (tiles !== all) return@post
                for (new in fresh) {
                    val tile = all[new.index]
                    tile.bitmap?.let { spares += Spare(it, frame) }
                    tile.bitmap = new.bitmap
                    tile.seen = new.version
                }
                for (bitmap in free) spares.addFirst(Spare(bitmap, 0))
                generation = target
                invalidate()
            }
        }
    }

    override fun onDraw(canvas: Canvas) {
        if (!live) return
        canvas.save()
        canvas.translate(place[1] * density, place[2] * density)
        canvas.scale(place[0] * density, place[0] * density)
        for (tile in tiles) {
            tile.bitmap?.let { canvas.drawBitmap(it, tile.x.toFloat(), tile.y.toFloat(), paint) }
        }
        canvas.restore()
        if (place[5] > 0f) {
            canvas.save()
            canvas.translate(place[3] * density, place[4] * density)
            canvas.drawPath(pointer, pointerFill)
            canvas.drawPath(pointer, pointerEdge)
            canvas.restore()
        }
    }

    // ---------------------------------------------------------------- touches

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN && control) requestFocus()
        return forward(this, event, KrCore::touch) || super.onTouchEvent(event)
    }

    /** Nothing may stay pressed on the computer when this app stops listening. */
    private fun leave() {
        KrCore.touch(SystemClock.uptimeMillis().toDouble(), 0f, 0f, 3, 0)
        KrCore.releaseAll()
    }

    // --------------------------------------------------------------- keyboard

    fun showKeyboard(show: Boolean) {
        val keyboard = context.getSystemService(InputMethodManager::class.java)
        if (typing && !show) {
            typing = false
            closeKeyboard()
            onKeyboardClosed()
        } else if (!typing && show && control) {
            typing = true
            keyboardSeen = false
            requestFocus()
            keyboard.restartInput(this)
            keyboard.showSoftInput(this, 0)
        }
    }

    private fun closeKeyboard() {
        context.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(windowToken, 0)
    }

    /** The person closed it with the system's own gesture or button. */
    private fun watchKeyboard() {
        if (!typing) return
        val insets = rootWindowInsets ?: return
        val open = if (Build.VERSION.SDK_INT >= 30) {
            insets.isVisible(WindowInsets.Type.ime())
        } else {
            @Suppress("DEPRECATION")
            insets.systemWindowInsetBottom > 150 * density
        }
        if (open) keyboardSeen = true else if (keyboardSeen) showKeyboard(false)
    }

    override fun onFocusChanged(gained: Boolean, direction: Int, previous: android.graphics.Rect?) {
        super.onFocusChanged(gained, direction, previous)
        if (gained) {
            // A text field in a sheet may leave its keyboard open when the focus comes back.
            if (!typing) closeKeyboard()
            return
        }
        leave()
        if (typing) {
            typing = false
            onKeyboardClosed()
        }
    }

    /** Only while the keyboard is wanted: Android opens it by itself for a focused text editor. */
    override fun onCheckIsTextEditor() = control && typing

    override fun onCreateInputConnection(info: EditorInfo): InputConnection? {
        if (!control || !typing) return null
        // Plain keys: no suggestions, corrections or full-screen editor.
        info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
        info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_ACTION_NONE
        return Typed()
    }

    /** Sends what the keyboard commits. Text still being composed waits. */
    private inner class Typed : BaseInputConnection(this, false) {
        private var composing = ""

        override fun commitText(text: CharSequence, cursor: Int): Boolean {
            composing = ""
            send(text.toString())
            return true
        }

        override fun setComposingText(text: CharSequence, cursor: Int): Boolean {
            composing = text.toString()
            return true
        }

        override fun finishComposingText(): Boolean {
            val text = composing
            composing = ""
            send(text)
            return true
        }

        override fun deleteSurroundingText(before: Int, after: Int): Boolean {
            repeat(before) { press("Backspace") }
            repeat(after) { press("Delete") }
            return true
        }

        override fun performEditorAction(action: Int): Boolean {
            press("Enter")
            return true
        }

        private fun send(text: String) {
            if (text.isEmpty()) return
            KrCore.type(text, modifiers)
            if (modifiers.isNotEmpty()) onModifiersUsed()
        }
    }

    private val chords = HashSet<String>()

    private fun isModifier(code: String) = listOf("Control", "Shift", "Alt", "Meta").any(code::startsWith)

    private fun chord(code: String) {
        KrCore.call("pressKeys", JSONObject().put("keys", "$modifiers+$code").toString())
        onModifiersUsed()
    }

    private fun press(code: String) {
        if (modifiers.isNotEmpty()) return chord(code)
        KrCore.key(code, true)
        KrCore.key(code, false)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean = pass(keyCode, true) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean = pass(keyCode, false) || super.onKeyUp(keyCode, event)

    private fun pass(keyCode: Int, down: Boolean): Boolean {
        val code = (if (control) keyCodes[keyCode] else null) ?: return false
        when {
            // With keys held on the key bar, a key is a whole chord.
            down && modifiers.isNotEmpty() && !isModifier(code) -> {
                chords += code
                chord(code)
            }
            !down && chords.remove(code) -> Unit
            else -> KrCore.key(code, down)
        }
        return true
    }
}
