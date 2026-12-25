package exact.local.remote

import java.nio.ByteBuffer

/**
 * The Rust core's interface: crates/kr-mobile/src/jni.rs. Keep both in step.
 *
 * Parameters go in this order: Double, Float, Int, Long, String, ByteBuffer,
 * Boolean, FloatArray, LongArray. In a release build R8 sorts a method's
 * parameters by type, also for native methods, and Exact has no way to give a
 * module its own keep rule. Rust would then read the wrong registers. Sorted
 * here already, they stay as they are; release/check-android.sh makes sure.
 */
internal object KrCore {
    external fun start(config: String): Boolean
    external fun call(name: String, args: String): String?
    external fun nextState(timeoutMs: Int, seen: Long): String?
    external fun takeClipboard(): String?

    /** [sizes]: epoch, width, height, generation, holds, taps, clicks. [place]: scale, x, y, pointer x, y, shown. */
    external fun frame(now: Double, width: Float, height: Float, place: FloatArray, sizes: LongArray): Boolean
    external fun screenTile(epoch: Int, index: Int, seen: Long, out: ByteBuffer): Long

    external fun touch(now: Double, x: Float, y: Float, phase: Int, id: Long)
    external fun pad(now: Double, x: Float, y: Float, phase: Int, id: Long)
    external fun showAll()
    external fun type(text: String, modifiers: String)
    external fun key(code: String, down: Boolean)
    external fun releaseAll()
}
