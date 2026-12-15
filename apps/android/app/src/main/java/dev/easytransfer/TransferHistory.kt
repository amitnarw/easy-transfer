package dev.easytransfer

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** One finished (or failed) transfer, as shown on the History screen. */
data class HistoryEntry(
    /** Epoch millis when the transfer settled. */
    val ts: Long,
    /** "sent" or "received". */
    val direction: String,
    /** True when every file completed; false = failed/cancelled/rejected. */
    val ok: Boolean,
    /** Other device's name (or address / room fallback). */
    val peer: String,
    /** File names transferred (just names, never full paths). */
    val files: List<String>,
    /** Sum of file sizes in bytes (0 when unknown). */
    val totalBytes: Long,
    /** Receive staging dir for received entries, "" for sends. */
    val dest: String = "",
)

/**
 * On-device transfer history: a capped JSON journal in filesDir,
 * written by [TransferService] the moment a transfer settles (so
 * background completions are recorded even with the UI closed) and
 * read by the History screen. Corrupt/missing files degrade to an
 * empty list; recording never throws into the transfer path.
 */
object TransferHistory {

    private const val FILE_NAME = "transfer_history.json"
    private const val CAP = 200

    private val lock = Any()

    @Volatile
    private var appContext: Context? = null

    private var loaded = false

    /** Newest first. The UI collects this directly. */
    val entries = MutableStateFlow<List<HistoryEntry>>(emptyList())

    /** Idempotent; safe to call from the service and the UI. */
    fun init(context: Context) {
        synchronized(lock) {
            if (loaded) return
            appContext = context.applicationContext
            entries.value = loadLocked(context.applicationContext)
            loaded = true
        }
    }

    fun add(entry: HistoryEntry) {
        val ctx = appContext ?: return
        synchronized(lock) {
            val next = (listOf(entry) + entries.value).take(CAP)
            entries.value = next
            saveLocked(ctx, next)
        }
    }

    fun clear() {
        val ctx = appContext ?: return
        synchronized(lock) {
            entries.value = emptyList()
            saveLocked(ctx, emptyList())
        }
    }

    private fun file(ctx: Context) = File(ctx.filesDir, FILE_NAME)

    private fun loadLocked(ctx: Context): List<HistoryEntry> {
        return try {
            val text = file(ctx).readText()
            val arr = JSONArray(text)
            val out = mutableListOf<HistoryEntry>()
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                val filesArr = o.optJSONArray("files") ?: JSONArray()
                val names = mutableListOf<String>()
                for (j in 0 until filesArr.length()) {
                    names.add(filesArr.optString(j))
                }
                out.add(
                    HistoryEntry(
                        ts = o.optLong("ts", 0L),
                        direction = o.optString("direction", "sent"),
                        ok = o.optBoolean("ok", false),
                        peer = o.optString("peer"),
                        files = names,
                        totalBytes = o.optLong("totalBytes", 0L),
                        dest = o.optString("dest"),
                    ),
                )
            }
            out
        } catch (t: Throwable) {
            emptyList()
        }
    }

    private fun saveLocked(ctx: Context, list: List<HistoryEntry>) {
        try {
            val arr = JSONArray()
            list.forEach { e ->
                arr.put(
                    JSONObject().apply {
                        put("ts", e.ts)
                        put("direction", e.direction)
                        put("ok", e.ok)
                        put("peer", e.peer)
                        put("files", JSONArray(e.files))
                        put("totalBytes", e.totalBytes)
                        put("dest", e.dest)
                    },
                )
            }
            val target = file(ctx)
            val tmp = File(ctx.filesDir, "$FILE_NAME.tmp")
            tmp.writeText(arr.toString())
            if (!tmp.renameTo(target)) {
                target.writeText(arr.toString())
                tmp.delete()
            }
        } catch (t: Throwable) {
            // History is best-effort: never disturb a transfer for it.
        }
    }
}
