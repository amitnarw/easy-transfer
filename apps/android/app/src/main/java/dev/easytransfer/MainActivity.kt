package dev.easytransfer

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.net.wifi.WifiNetworkSpecifier
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.provider.OpenableColumns
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.font.FontWeight
import androidx.core.content.ContextCompat
import androidx.documentfile.provider.DocumentFile
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import dev.easytransfer.ffi.deviceFingerprint
import dev.easytransfer.ffi.devicePublicKeyB64
import dev.easytransfer.ffi.engineVersion
import dev.easytransfer.ffi.generateTypedPairing
import dev.easytransfer.ffi.hashFile
import dev.easytransfer.ffi.newRoomSecret
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.util.Locale

/**
 * P1 slice UI: the engine runs in [TransferService] (foreground, survives
 * backgrounding); this Activity collects picks, copies picked files to
 * cache, shows the BLAKE3 hash, and queues sends to the service. Receives
 * stage in app files/incoming, then the service copies finished files to
 * the user-picked SAF receive folder (if any) and deletes the staging
 * copy. Engine calls are blocking and stay off the UI thread;
 * `sendFiles`/`serveOnce`
 * are invoked by the service.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Publish JNI context for iroh DNS before any endpoint can be
        // bound (idempotent; also done in TransferService/TvActivity —
        // there is no Application subclass, so every entry point's
        // onCreate is an earliest-safe hook and dedupes in NativeBridge).
        NativeBridge.installOnce(this)
        // Idempotent engine identity init (also done in TransferService):
        // makes the cert fingerprint available before the service starts.
        TransferService.ensureIdentity(this)
        setContent {
            // Sample-kit theme: same layout in Light and Dark; the
            // choice (System/Light/Dark) is remembered on this device.
            var themeMode by remember {
                mutableStateOf(
                    getSharedPreferences(TransferService.PREFS, MODE_PRIVATE)
                        .getString("theme_mode", "system")
                        ?.takeIf { it == "light" || it == "dark" || it == "system" }
                        ?: "system",
                )
            }
            val dark = when (themeMode) {
                "dark" -> true
                "light" -> false
                else -> isSystemInDarkTheme()
            }
            // Sample-matched schemes: warm beige + white cards + orange
            // accent in Light; near-black + vivid tinted cards in Dark.
            val scheme = if (dark) {
                darkColorScheme(
                    primary = Color(0xFFFB923C),
                    onPrimary = Color(0xFF431407),
                    primaryContainer = Color(0xFF3A2413),
                    onPrimaryContainer = Color(0xFFFFEDD5),
                    secondary = Color(0xFF60A5FA),
                    onSecondary = Color(0xFF0B1E3A),
                    background = Color(0xFF08080D),
                    onBackground = Color(0xFFF6F1EA),
                    surface = Color(0xFF16161F),
                    onSurface = Color(0xFFF6F1EA),
                    surfaceVariant = Color(0xFF232331),
                    onSurfaceVariant = Color(0xFFA89C90),
                    outline = Color(0xFF3A3A4A),
                    error = Color(0xFFFF6B6B),
                )
            } else {
                lightColorScheme(
                    primary = Color(0xFFF97316),
                    onPrimary = Color.White,
                    primaryContainer = Color(0xFFFFEAD9),
                    onPrimaryContainer = Color(0xFF7C2D12),
                    secondary = Color(0xFF2563EB),
                    onSecondary = Color.White,
                    background = Color(0xFFF3EDE6),
                    onBackground = Color(0xFF211A15),
                    surface = Color.White,
                    onSurface = Color(0xFF211A15),
                    surfaceVariant = Color(0xFFFBF4EC),
                    onSurfaceVariant = Color(0xFF8A7A6D),
                    outline = Color(0xFFE9DCCF),
                    error = Color(0xFFDC2626),
                )
            }
            MaterialTheme(colorScheme = scheme) {
                EasyTransferScreen(
                    themeMode = themeMode,
                    onThemeModeChange = { mode ->
                        themeMode = mode
                        getSharedPreferences(TransferService.PREFS, MODE_PRIVATE)
                            .edit()
                            .putString("theme_mode", mode)
                            .apply()
                    },
                )
            }
        }
    }
}

private const val TEST_FILE_MB = 16
private const val TEST_FILE_NAME = "et-test.bin"

private fun startSendService(
    context: Context, path: String, peer: String, expectedFingerprint: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_SEND
        putExtra(TransferService.EXTRA_PATH, path)
        putExtra(TransferService.EXTRA_PEER, peer)
        if (!expectedFingerprint.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_EXPECTED_FP, expectedFingerprint)
        }
    }
    ContextCompat.startForegroundService(context, intent)
}

private fun startWanServeService(
    context: Context, dir: String, signalingUrl: String, roomHex: String, secretHex: String
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_WAN_SERVE
        putExtra(TransferService.EXTRA_DIR, dir)
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
    }
    ContextCompat.startForegroundService(context, intent)
}

private fun stopWanServeService(context: Context) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_WAN_STOP
    }
    ContextCompat.startForegroundService(context, intent)
}

private fun startWanSendService(
    context: Context, paths: List<String>, signalingUrl: String,
    roomHex: String, secretHex: String, expectedFingerprint: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_WAN_SEND
        putStringArrayListExtra(TransferService.EXTRA_PATHS, ArrayList(paths))
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
        if (!expectedFingerprint.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_EXPECTED_FP, expectedFingerprint)
        }
    }
    ContextCompat.startForegroundService(context, intent)
}

private fun startDirectServeService(
    context: Context, dir: String, signalingUrl: String, roomHex: String, secretHex: String
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_DIRECT_SERVE
        putExtra(TransferService.EXTRA_DIR, dir)
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
    }
    ContextCompat.startForegroundService(context, intent)
}

private fun startDirectSendService(
    context: Context, paths: List<String>, signalingUrl: String,
    roomHex: String, secretHex: String, expectedFingerprint: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_DIRECT_SEND
        putStringArrayListExtra(TransferService.EXTRA_PATHS, ArrayList(paths))
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
        if (!expectedFingerprint.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_EXPECTED_FP, expectedFingerprint)
        }
    }
    ContextCompat.startForegroundService(context, intent)
}

/** Pin (or, with null/blank, clear) the expected cert fingerprint for sends. */
private fun setExpectedFp(context: Context, fingerprint: String?) {
    val editor = context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE).edit()
    if (fingerprint.isNullOrBlank()) {
        editor.remove(TransferService.KEY_EXPECTED_FP)
    } else {
        editor.putString(TransferService.KEY_EXPECTED_FP, fingerprint)
    }
    editor.apply()
}

private fun expectedFp(context: Context): String? =
    context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)
        .getString(TransferService.KEY_EXPECTED_FP, null)
        ?.takeIf { it.isNotBlank() }

// ---------- Premium icon set (same shapes as desktop Icons.tsx) ----------

private fun iconRes(kind: String): Int = when (kind) {
    "phone" -> R.drawable.et_phone
    "tv" -> R.drawable.et_tv
    "wifi" -> R.drawable.et_wifi
    "hotspot" -> R.drawable.et_hotspot
    "shield" -> R.drawable.et_shield
    "check" -> R.drawable.et_check
    "send" -> R.drawable.et_send
    "receive" -> R.drawable.et_receive
    "folder" -> R.drawable.et_folder
    "radar" -> R.drawable.et_radar
    "globe" -> R.drawable.et_globe
    "home" -> R.drawable.et_home
    "chevron" -> R.drawable.et_chevron
    "chevron-right" -> R.drawable.et_chevron_right
    "x" -> R.drawable.et_x
    "file" -> R.drawable.et_file
    else -> R.drawable.et_laptop
}

private fun deviceKind(label: String): String {
    val t = label.lowercase(Locale.US)
    return when {
        t.contains("mobile") || t.contains("phone") || t.contains("android") -> "phone"
        t.contains("tv") -> "tv"
        else -> "laptop"
    }
}

@Composable
private fun EtIcon(
    kind: String,
    size: Int = 26,
    tint: Color = MaterialTheme.colorScheme.onSurface,
) {
    Icon(
        painter = painterResource(iconRes(kind)),
        contentDescription = null,
        tint = tint,
        modifier = Modifier.size(size.dp),
    )
}

/** Soft rounded tile behind an icon (device cards, widgets, hero).
 *  Sample-style: each kind gets its own saturated tint (orange send,
 *  blue receive, amber Wi-Fi/hotspot, green shield/check, violet globe). */
@Composable
private fun IconTile(kind: String, size: Int = 26, tile: Int = 54) {
    val tint = when (kind) {
        "send", "radar", "phone", "laptop", "tv" -> Color(0xFFF97316)
        "receive", "folder" -> Color(0xFF3B82F6)
        "wifi", "hotspot" -> Color(0xFFF59E0B)
        "shield", "check" -> Color(0xFF22C55E)
        "globe" -> Color(0xFFA855F7)
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }
    Box(
        modifier = Modifier
            .size(tile.dp)
            .background(
                tint.copy(alpha = 0.16f),
                RoundedCornerShape(17.dp),
            ),
        contentAlignment = Alignment.Center,
    ) {
        EtIcon(kind, size = size, tint = tint)
    }
}

/** Phone ··· Wi-Fi ··· laptop line art for hero / progress. */
@Composable
private fun DeviceArt(left: String, right: String, leftLabel: String, rightLabel: String) {
    val transition = rememberInfiniteTransition(label = "dots")
    val pulse by transition.animateFloat(
        initialValue = 0.3f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(700), RepeatMode.Reverse),
        label = "dot",
    )
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(verticalAlignment = Alignment.Top) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            IconTile(left, size = 30, tile = 60)
            Spacer(Modifier.height(4.dp))
            Text(leftLabel, style = MaterialTheme.typography.bodySmall)
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.padding(top = 20.dp, start = 8.dp, end = 8.dp),
        ) {
            Text("•", color = muted.copy(alpha = pulse), style = MaterialTheme.typography.titleLarge)
            EtIcon("wifi", size = 22, tint = muted)
            Text("•", color = muted.copy(alpha = pulse), style = MaterialTheme.typography.titleLarge)
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            IconTile(right, size = 30, tile = 60)
            Spacer(Modifier.height(4.dp))
            Text(rightLabel, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Staggered screen entrance: fade + rise. Honors reduced motion. */
@Composable
private fun AnimIn(delayMs: Int = 0, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val reduce = remember {
        try {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            ) == 0f
        } catch (t: Throwable) {
            false
        }
    }
    var entered by remember { mutableStateOf(reduce) }
    LaunchedEffect(Unit) {
        if (!reduce) {
            delay(delayMs.toLong())
            entered = true
        }
    }
    val p by animateFloatAsState(
        targetValue = if (entered) 1f else 0f,
        animationSpec = tween(480, easing = FastOutSlowInEasing),
        label = "enter",
    )
    Box(
        modifier = Modifier.graphicsLayer {
            alpha = p
            translationY = (1f - p) * 44f
        },
    ) { content() }
}

/** Radar pulse shown while looking for devices. */
@Composable
private fun RadarPulse() {
    val transition = rememberInfiniteTransition(label = "radar")
    val scale by transition.animateFloat(
        initialValue = 0.4f,
        targetValue = 1.15f,
        animationSpec = infiniteRepeatable(tween(1600), RepeatMode.Reverse),
        label = "radarScale",
    )
    Box(contentAlignment = Alignment.Center, modifier = Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .size((84 * scale).dp)
                .background(
                    MaterialTheme.colorScheme.primary.copy(alpha = 0.10f * (1f - scale + 0.4f)),
                    RoundedCornerShape(50.dp),
                ),
        )
        EtIcon("radar", size = 42, tint = MaterialTheme.colorScheme.primary)
    }
}

/** One discovered/recent device as a tappable premium card row. */
@Composable
private fun DeviceCardRow(
    kind: String,
    name: String,
    sub: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surface,
        contentColor = MaterialTheme.colorScheme.onSurface,
        shadowElevation = 3.dp,
        border = BorderStroke(
            if (selected) 2.dp else 1.dp,
            if (selected) {
                MaterialTheme.colorScheme.primary
            } else {
                MaterialTheme.colorScheme.outline
            },
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconTile(kind)
            Spacer(Modifier.size(14.dp))
            Column(Modifier.weight(1f)) {
                Text(name, style = MaterialTheme.typography.titleMedium)
                Text(sub, style = MaterialTheme.typography.bodyMedium)
            }
            EtIcon(
                if (selected) "check" else "chevron-right",
                size = 24,
                tint = if (selected) {
                    Color(0xFF22C55E)
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        }
    }
}

@Composable
private fun EasyTransferScreen(themeMode: String, onThemeModeChange: (String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val logLines = remember { mutableStateListOf<String>() }
    var peer by remember { mutableStateOf("") }
    var receiveFolder by remember { mutableStateOf(safFolderLabel(context)) }
    var sending by remember { mutableStateOf(false) }
    var lastServiceStatus by remember { mutableStateOf("") }

    // Simple screens (default): home -> send / receive, one step at a
    // time. The full console stays under "Advanced tools".
    var screen by remember { mutableStateOf("home") }
    var advanced by remember { mutableStateOf(false) }
    var lanReceiving by remember { mutableStateOf(false) }

    val prefs = context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)
    // Design-preview selection (owner picks among A/B/C on the phone;
    // temporary switcher, removed once the winner is ported everywhere).
    var designVariant by remember {
        mutableStateOf(
            prefs.getString("design_variant", "A")
                ?.takeIf { it == "A" || it == "B" || it == "C" } ?: "A",
        )
    }
    var signalingUrl by remember {
        mutableStateOf(prefs.getString(TransferService.KEY_SIGNALING_URL, "").orEmpty())
    }
    var wanRoomHex by remember {
        mutableStateOf(prefs.getString(TransferService.KEY_WAN_ROOM_HEX, "").orEmpty())
    }
    var wanSecretHex by remember {
        mutableStateOf(prefs.getString(TransferService.KEY_WAN_SECRET_HEX, "").orEmpty())
    }
    var typedDigits by remember { mutableStateOf("") }
    var typedPhrase by remember { mutableStateOf("") }
    var typedDigitsDisplay by remember { mutableStateOf("") }
    var typedPhraseDisplay by remember { mutableStateOf("") }
    var wanQrPayload by remember { mutableStateOf<String?>(null) }
    val wanQrBitmap = remember(wanQrPayload) { wanQrPayload?.let { generateQrBitmap(it) } }
    // Laptop-hotspot join fields (persisted so repeat joins are one tap).
    var hotspotSsid by remember {
        mutableStateOf(prefs.getString("hotspot_ssid", "").orEmpty())
    }
    var hotspotPass by remember {
        mutableStateOf(prefs.getString("hotspot_pass", "").orEmpty())
    }
    // Cache-copy local paths queued for a WAN send (populated by pick/share/
    // generated staging below, plus the WAN-only picker).
    val queuedFiles = remember { mutableStateListOf<File>() }

    // Recent devices (Home one-tap repeat sends), remembered on device.
    val recentPeers = remember {
        mutableStateListOf<PeerUi>().apply {
            try {
                val arr = org.json.JSONArray(
                    prefs.getString("recent_peers", "[]") ?: "[]",
                )
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(
                        PeerUi(
                            label = o.optString("name"),
                            address = o.optString("address"),
                            fingerprint = o.optString("fp"),
                        ),
                    )
                }
            } catch (t: Throwable) {
                // Corrupt prefs: start with no recents.
            }
        }
    }

    fun rememberPeer(p: PeerUi) {
        val name = p.label.substringBefore(" (").ifBlank { p.label }
        val entry = PeerUi(name, p.address, p.fingerprint)
        val existing = recentPeers.firstOrNull { it.address == p.address }
        if (existing != null) recentPeers.remove(existing)
        recentPeers.add(0, entry)
        while (recentPeers.size > 4) recentPeers.removeAt(recentPeers.lastIndex)
        try {
            val arr = org.json.JSONArray()
            recentPeers.forEach { r ->
                arr.put(
                    JSONObject().apply {
                        put("name", r.label)
                        put("address", r.address)
                        put("fp", r.fingerprint)
                    },
                )
            }
            prefs.edit().putString("recent_peers", arr.toString()).apply()
        } catch (t: Throwable) {
            // Recents last this session only.
        }
    }

    fun pickPeer(p: PeerUi) {
        peer = p.address
        setExpectedFp(context, p.fingerprint.takeIf { it.isNotBlank() })
        rememberPeer(p)
        logLines.add("device picked: ${p.label}")
    }

    // Reduced motion (system animator scale 0) disables entrances.
    val reduceMotion = remember {
        try {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            ) == 0f
        } catch (t: Throwable) {
            false
        }
    }
    var screenEntered by remember(screen, advanced) { mutableStateOf(reduceMotion) }
    LaunchedEffect(screen, advanced) {
        screenEntered = reduceMotion
        delay(16)
        screenEntered = true
    }
    val enterP by animateFloatAsState(
        targetValue = if (screenEntered) 1f else 0f,
        animationSpec = tween(420, easing = FastOutSlowInEasing),
        label = "screen",
    )

    fun log(msg: String) {
        logLines.add(msg)
    }

    /** Plain-words version of a service status line for the simple screens. */
    fun humanStatus(s: String): String {
        val lower = s.lowercase(Locale.US)
        return when {
            s.isBlank() || s == "idle" -> "Ready when you are."
            lower.contains("sent ") || lower.contains("complete") || lower.contains("done") ->
                "Done. The file arrived."
            lower.contains("sending") -> "Sending your file…"
            lower.contains("discover") -> "Looking for devices…"
            lower.contains("receiv") -> "Receiving…"
            lower.contains("listen") || lower.contains("waiting") -> "Ready. Waiting for files."
            lower.contains("fail") || lower.contains("error") || lower.contains("unavailable") ->
                "Something went wrong. Try again."
            else -> "Working…"
        }
    }

    fun persistWanPrefs() {
        prefs.edit()
            .putString(TransferService.KEY_SIGNALING_URL, signalingUrl)
            .putString(TransferService.KEY_WAN_ROOM_HEX, wanRoomHex)
            .putString(TransferService.KEY_WAN_SECRET_HEX, wanSecretHex)
            .apply()
    }

    fun persistHotspotPrefs() {
        prefs.edit()
            .putString("hotspot_ssid", hotspotSsid)
            .putString("hotspot_pass", hotspotPass)
            .apply()
    }

    val serviceStatus by TransferService.status.collectAsState()
    val discovered by TransferService.peers.collectAsState()
    val transferProgress by TransferService.progress.collectAsState()
    val wanReceiving by TransferService.wanServing.collectAsState()
    val wanSending by TransferService.wanSending.collectAsState()

    // Shared plain progress block for the simple screens: device-to-device
    // header, big % ring, one plain status line (sample-kit structure).
    val simpleProgress: @Composable () -> Unit = {
        if (transferProgress >= 0f) {
            val other = discovered.firstOrNull { it.address == peer }
            val otherName = other?.label?.substringBefore(" (")?.ifBlank { other.label }
                ?: "Other device"
            val otherIcon = deviceKind(other?.label ?: "")
            val isDarkScheme = MaterialTheme.colorScheme.background == Color(0xFF08080D)
            val accent = if (isDarkScheme) Color(0xFFFB923C) else Color(0xFFEA580C)
            val doneColor = if (isDarkScheme) Color(0xFF34D399) else Color(0xFF16A34A)
            Spacer(Modifier.height(16.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.weight(1f),
                ) {
                    EtIcon(if (lanReceiving) otherIcon else "phone", size = 38)
                    Text(
                        if (lanReceiving) otherName else "This phone",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(top = 12.dp),
                ) {
                    Text("• •", style = MaterialTheme.typography.bodyMedium)
                    EtIcon("wifi", size = 22)
                    Text("• •", style = MaterialTheme.typography.bodyMedium)
                }
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.weight(1f),
                ) {
                    EtIcon(if (lanReceiving) "phone" else otherIcon, size = 38)
                    Text(
                        if (lanReceiving) "This phone" else otherName,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
            Box(
                modifier = Modifier.fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
            Box(modifier = Modifier.size(150.dp)) {
                CircularProgressIndicator(
                    progress = { transferProgress },
                    modifier = Modifier.fillMaxSize(),
                    strokeWidth = 10.dp,
                    color = accent,
                    trackColor = MaterialTheme.colorScheme.surfaceVariant,
                )
                if (transferProgress >= 1f) {
                    Box(Modifier.align(Alignment.Center)) {
                        EtIcon("check", size = 44, tint = doneColor)
                    }
                } else {
                    Text(
                        "${(transferProgress * 100).toInt()}%",
                        modifier = Modifier.align(Alignment.Center),
                        style = MaterialTheme.typography.headlineMedium,
                    )
                }
            }
            }
            Spacer(Modifier.height(8.dp))
            Text(humanStatus(serviceStatus), style = MaterialTheme.typography.titleMedium)
            Text(
                "You can close this and come back.",
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }

    // Appearance picker (System / Light / Dark), same row in both apps.
    val appearancePicker: @Composable () -> Unit = {
        Row(Modifier.fillMaxWidth()) {
            listOf("system" to "System", "light" to "Light", "dark" to "Dark").forEach { (value, label) ->
                val selected = themeMode == value
                Button(
                    onClick = { onThemeModeChange(value) },
                    modifier = Modifier.weight(1f).padding(horizontal = 4.dp).height(52.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (selected) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.surfaceVariant
                        },
                        contentColor = if (selected) {
                            MaterialTheme.colorScheme.onPrimary
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        },
                    ),
                ) { Text(if (selected) "✓ $label" else label) }
                Spacer(Modifier.height(4.dp))
            }
        }
    }
    LaunchedEffect(serviceStatus) {
        if (serviceStatus.isNotEmpty() && serviceStatus != lastServiceStatus) {
            lastServiceStatus = serviceStatus
            // %-progress lines are shown on the progress bar, not spammed into the log.
            val isPercentLine = Regex("\\d+% \\(").containsMatchIn(serviceStatus)
            if (serviceStatus != "idle" && !isPercentLine) log("service: $serviceStatus")
        }
    }

    val notifPermLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            log("notifications permission granted=$granted")
        }

    LaunchedEffect(Unit) {
        val version = withContext(Dispatchers.IO) {
            try {
                engineVersion()
            } catch (t: Throwable) {
                "load failed: ${t.message}"
            }
        }
        log("engine $version")
        log("Ready when you are.")
        // Press-only on open: look for devices right away and be ready
        // to receive. Opening the app is the only step.
        try {
            val dir = File(context.filesDir, "incoming").apply { mkdirs() }
            val serveIntent = Intent(context, TransferService::class.java).apply {
                action = TransferService.ACTION_SERVE
                putExtra(TransferService.EXTRA_DIR, dir.absolutePath)
            }
            ContextCompat.startForegroundService(context, serveIntent)
            lanReceiving = true
            val discoverIntent = Intent(context, TransferService::class.java).apply {
                action = TransferService.ACTION_DISCOVER
            }
            ContextCompat.startForegroundService(context, discoverIntent)
        } catch (t: Throwable) {
            log("auto-ready failed: ${t.message}")
        }
        // Needed so background receive prompts are visible in the shade.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            notifPermLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    /** Copy/generate + hash on IO, then hand the actual send to the service. */
    fun prepareAndQueueSend(work: suspend () -> File, label: String) {
        scope.launch {
            sending = true
            try {
                val file = work()
                if (queuedFiles.none { it.absolutePath == file.absolutePath }) {
                    queuedFiles.add(file)
                }
                val hash = withContext(Dispatchers.IO) { hashFile(file.absolutePath) }
                log("$label hash=$hash")
                startSendService(context, file.absolutePath, peer.trim(), expectedFp(context))
                log("send queued -> ${peer.trim()} (service)")
            } catch (t: Throwable) {
                log("send failed: ${t.message}")
            } finally {
                sending = false
            }
        }
    }

    /** Stage a cache copy for the WAN queue only (no LAN send). */
    fun prepareAndQueueForWan(work: suspend () -> File, label: String) {
        scope.launch {
            sending = true
            try {
                val file = work()
                val hash = withContext(Dispatchers.IO) { hashFile(file.absolutePath) }
                log("$label hash=$hash")
                if (queuedFiles.none { it.absolutePath == file.absolutePath }) {
                    queuedFiles.add(file)
                }
                log("queued for WAN: ${file.name} (${queuedFiles.size} file(s))")
            } catch (t: Throwable) {
                log("WAN queue failed: ${t.message}")
            } finally {
                sending = false
            }
        }
    }

    val treePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            scope.launch(Dispatchers.IO) {
                try {
                    context.contentResolver.takePersistableUriPermission(
                        uri,
                        Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                    )
                    context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)
                        .edit()
                        .putString(TransferService.KEY_SAF_TREE, uri.toString())
                        .apply()
                    receiveFolder = safFolderLabel(context)
                    log("receive folder: $receiveFolder")
                } catch (t: Throwable) {
                    log("receive folder failed: ${t.message}")
                }
            }
        }
    }

    /**
     * Validate a scanned QR payload (docs/protocol.md §1) and fill the peer
     * field. When the payload carries a fingerprint, pin it as expected_fp:
     * with TLS the sender verifies the receiver's cert against it (v1
     * payloads' fp is treated the same way — against a new peer the engine
     * pin simply fails loudly). The scanned fp is NOT added to the trust
     * store (that store trusts *senders*, and QR is unauthenticated).
     *
     * v2 WAN payloads additionally carry room+secret (+sig_url/fp): fill the
     * WAN fields/prefs (and expected_fp) and log "WAN pairing loaded from
     * QR". A v2 payload has no ip/port, so WAN handling alone returns true;
     * v1 LAN behavior is unchanged when room/secret are absent.
     */
    fun applyQrPayload(raw: String): Boolean {
        return try {
            if (raw.length > 2048) return false
            val obj = JSONObject(raw)
            if (obj.optInt("v", 0) < 1) return false
            var wanHandled = false
            val room = obj.optString("room")
            val secret = obj.optString("secret")
            if (room.isNotBlank() && secret.isNotBlank()) {
                wanRoomHex = room
                wanSecretHex = secret
                val sigUrl = obj.optString("sig_url")
                if (sigUrl.isNotBlank()) signalingUrl = sigUrl
                persistWanPrefs()
                val wanFp = obj.optString("fp")
                setExpectedFp(context, wanFp.takeIf { it.isNotBlank() })
                log("WAN pairing loaded from QR: room $room fp=${wanFp.take(8)}")
                wanHandled = true
            }
            val ip = obj.optString("ip")
            val port = obj.optInt("port", 0)
            val lanValid =
                Regex("^\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}$").matches(ip) &&
                    ip.split('.').none { it.toInt() > 255 } && port in 1..65535
            if (lanValid) {
                peer = "$ip:$port"
                val fp = obj.optString("fp")
                setExpectedFp(context, fp.takeIf { it.isNotBlank() })
                val name = obj.optString("name").ifBlank { "?" }
                log("QR peer: $name -> $peer fp=${fp.take(8)}")
                true
            } else {
                wanHandled
            }
        } catch (t: Throwable) {
            false
        }
    }

    /**
     * One-click join of the laptop's hotspot via [WifiNetworkSpecifier]
     * (Android 10+): the system shows a confirmation dialog (Android
     * forbids silent joins), and on approval we bind this process to the
     * local-only network so transfer sockets reach the PC, then start
     * discovery automatically. Pre-10 devices fall back to the system
     * Wi-Fi settings screen.
     */
    @androidx.annotation.RequiresApi(Build.VERSION_CODES.Q)
    fun joinHotspot() {
        val ssid = hotspotSsid.trim()
        if (ssid.isEmpty()) {
            log("Enter the laptop hotspot network name first (or scan its QR)")
            return
        }
        val builder = WifiNetworkSpecifier.Builder().setSsid(ssid)
        if (hotspotPass.isNotEmpty()) builder.setWpa2Passphrase(hotspotPass)
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .setNetworkSpecifier(builder.build())
            .build()
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        log("Joining laptop hotspot '$ssid' — confirm on the system dialog…")
        try {
            cm.requestNetwork(request, object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    cm.bindProcessToNetwork(network)
                    log("joined hotspot '$ssid'; discovering peers…")
                    val intent = Intent(context, TransferService::class.java).apply {
                        action = TransferService.ACTION_DISCOVER
                    }
                    ContextCompat.startForegroundService(context, intent)
                }

                override fun onLost(network: Network) {
                    cm.bindProcessToNetwork(null)
                    log("hotspot network lost")
                }

                override fun onUnavailable() {
                    log("hotspot join unavailable (declined, or wrong network/password?)")
                }
            }, android.os.Handler(Looper.getMainLooper()))
        } catch (t: Throwable) {
            log("hotspot join failed: ${t.message}")
        }
    }

    val hotspotPermLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    joinHotspot()
                }
            } else {
                log("Wi-Fi permission denied — join the hotspot from system Wi-Fi settings instead")
            }
        }

    fun requestJoinHotspot() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            log("In-app hotspot join needs Android 10+; opening Wi-Fi settings")
            try {
                context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS))
            } catch (t: Throwable) {
                log("Wi-Fi settings open failed: ${t.message}")
            }
            return
        }
        val perm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.NEARBY_WIFI_DEVICES
        } else {
            Manifest.permission.ACCESS_FINE_LOCATION
        }
        if (ContextCompat.checkSelfPermission(context, perm) == PackageManager.PERMISSION_GRANTED) {
            joinHotspot()
        } else {
            hotspotPermLauncher.launch(perm)
        }
    }

    // Share-sheet entry: ACTION_SEND with EXTRA_STREAM (single file).
    // Standard launch mode -> each share opens a fresh instance whose
    // LaunchedEffect consumes the intent exactly once.
    LaunchedEffect(Unit) {
        val uri = (context as? ComponentActivity)?.intent?.let { sharedStreamUri(it) }
        if (uri != null) {
            prepareAndQueueSend(
                work = {
                    withContext(Dispatchers.IO) { copyPicked(context, uri) }
                        .also { log("shared ${it.name} (${it.length()} bytes)") }
                },
                label = "shared"
            )
        }
    }

    /** Scan a code: a laptop hotspot code joins it; a device code picks that device. */
    fun startQrScan() {
        val options = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
            .build()
        GmsBarcodeScanning.getClient(context, options).startScan()
            .addOnSuccessListener { barcode ->
                val raw = barcode.rawValue.orEmpty()
                val wifi = parseWifiQr(raw)
                when {
                    wifi != null -> {
                        hotspotSsid = wifi.first
                        hotspotPass = wifi.second
                        persistHotspotPrefs()
                        log("Hotspot code read. Joining now…")
                        requestJoinHotspot()
                    }
                    applyQrPayload(raw) -> {
                        log("Code read. That device is picked.")
                        screen = "home"
                    }
                    else -> log("That code didn't work. Try scanning it again.")
                }
            }
            .addOnFailureListener { e -> log("Code scan didn't work: ${e.message}") }
            .addOnCanceledListener { log("Code scan stopped.") }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            prepareAndQueueSend(
                work = {
                    withContext(Dispatchers.IO) { copyPicked(context, uri) }
                        .also { log("picked ${it.name} (${it.length()} bytes)") }
                },
                label = "picked"
            )
        }
    }

    val wanPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            prepareAndQueueForWan(
                work = {
                    withContext(Dispatchers.IO) { copyPicked(context, uri) }
                        .also { log("picked for WAN ${it.name} (${it.length()} bytes)") }
                },
                label = "picked-wan"
            )
        }
    }

    // Far-away one-tap send: pick a file, it sends to the scanned code.
    /**
     * One-screen send: tap a device -> pick a file -> it sends (the picker
     * callback already sends on pick). A file staged by the share sheet
     * sends on the tap instead of opening the picker.
     */
    fun tapDeviceSend(p: PeerUi) {
        pickPeer(p)
        if (queuedFiles.isNotEmpty()) {
            queuedFiles.toList().forEach { file ->
                startSendService(context, file.absolutePath, peer.trim(), expectedFp(context))
            }
            log("send queued -> ${peer.trim()} (service)")
        } else {
            picker.launch(arrayOf("*/*"))
        }
    }

    val farPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            scope.launch {
                sending = true
                try {
                    val file = withContext(Dispatchers.IO) { copyPicked(context, uri) }
                    val hash = withContext(Dispatchers.IO) { hashFile(file.absolutePath) }
                    log("picked far ${file.name} hash=$hash")
                    startWanSendService(
                        context, listOf(file.absolutePath),
                        signalingUrl.trim(), wanRoomHex.trim(), wanSecretHex.trim(),
                        expectedFp(context),
                    )
                    log("far send queued: ${file.name}")
                } catch (t: Throwable) {
                    log("far send failed: ${t.message}")
                } finally {
                    sending = false
                }
            }
        }
    }

    /** Generate a far-away pairing + QR payload (shared by simple + advanced). */
    fun generateWanQrPairing() {
        scope.launch(Dispatchers.IO) {
            try {
                val rs = newRoomSecret()
                wanRoomHex = rs.roomHex
                wanSecretHex = rs.secretHex
                persistWanPrefs()
                val payload = JSONObject().apply {
                    put("v", 2)
                    put("name", TransferService.deviceAlias(context))
                    put("room", rs.roomHex)
                    put("secret", rs.secretHex)
                    put("pk", devicePublicKeyB64())
                    put("fp", deviceFingerprint())
                    put("sig_url", signalingUrl)
                }.toString()
                wanQrPayload = payload
                log("WAN QR pairing generated: room ${rs.roomHex}")
            } catch (t: Throwable) {
                log("WAN QR pairing failed: ${t.message}")
            }
        }
    }

    // Surface paints the theme background AND sets the content color,
    // so plain Text follows Light/Dark (dark text on black otherwise).
    Surface(
        modifier = Modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.background,
    ) {
    Box(modifier = Modifier.fillMaxSize()) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .statusBarsPadding()
            .verticalScroll(rememberScrollState())
            .graphicsLayer {
                alpha = enterP
                translationY = (1f - enterP) * 36f
            }
            .padding(
                start = 24.dp,
                end = 24.dp,
                top = 24.dp,
                bottom = 24.dp,
            )
    ) {
        if (!advanced) {
            Row(Modifier.fillMaxWidth()) {
                Spacer(Modifier.weight(1f))
                TextButton(onClick = { advanced = true }) { Text("Advanced tools") }
            }
            when (screen) {
                // One-screen Simple: Send and Receive live together in
                // this branch; "far" is the only separate simple task.
                "home" -> {
                    // Sample-style tinted gradient cards: warm Send,
                    // cool Receive, on the themed background.
                    val isDarkScheme =
                        MaterialTheme.colorScheme.background == Color(0xFF08080D)
                    // Card colors per design variant:
                    // A = white/navy cards, B = vivid gradients, C = white sheet cards.
                    val sendCardColors = when (designVariant) {
                        "A" -> if (isDarkScheme) {
                            listOf(Color(0xFF1E2942), Color(0xFF1E2942))
                        } else {
                            listOf(Color.White, Color.White)
                        }
                        "C" -> if (isDarkScheme) {
                            listOf(Color(0xFF1B1B1E), Color(0xFF1B1B1E))
                        } else {
                            listOf(Color.White, Color.White)
                        }
                        else -> if (isDarkScheme) {
                            listOf(Color(0xFF2B1A10), Color(0xFF17141C))
                        } else {
                            listOf(Color(0xFFFFE7D1), Color(0xFFFFD9EC))
                        }
                    }
                    val recvCardColors = when (designVariant) {
                        "A" -> if (isDarkScheme) {
                            listOf(Color(0xFF1E2942), Color(0xFF1E2942))
                        } else {
                            listOf(Color.White, Color.White)
                        }
                        "C" -> if (isDarkScheme) {
                            listOf(Color(0xFF1B1B1E), Color(0xFF1B1B1E))
                        } else {
                            listOf(Color.White, Color.White)
                        }
                        else -> if (isDarkScheme) {
                            listOf(Color(0xFF101C2E), Color(0xFF14141C))
                        } else {
                            listOf(Color(0xFFDCE8FF), Color(0xFFE4DCFF))
                        }
                    }
                    val heroDevices = discovered +
                        recentPeers.filter { r -> discovered.none { it.address == r.address } }
                    val heroDeviceName = heroDevices.firstOrNull()?.label
                        ?.substringBefore(" (")?.ifBlank { "Your laptop" } ?: "Your laptop"
                    // Temporary owner-selection switcher (top of Simple).
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "Design preview",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.size(10.dp))
                        listOf("A" to "Orange", "B" to "Bento", "C" to "Minimal").forEach { (code, label) ->
                            val selected = designVariant == code
                            Button(
                                onClick = {
                                    designVariant = code
                                    prefs.edit().putString("design_variant", code).apply()
                                },
                                modifier = Modifier.weight(1f).padding(horizontal = 3.dp).height(44.dp),
                                shape = RoundedCornerShape(14.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = if (selected) {
                                        MaterialTheme.colorScheme.primary
                                    } else {
                                        MaterialTheme.colorScheme.surfaceVariant
                                    },
                                    contentColor = if (selected) {
                                        MaterialTheme.colorScheme.onPrimary
                                    } else {
                                        MaterialTheme.colorScheme.onSurfaceVariant
                                    },
                                ),
                            ) { Text("$code · $label", style = MaterialTheme.typography.bodySmall) }
                        }
                    }
                    Spacer(Modifier.height(14.dp))
                    val rootBg = when (designVariant) {
                        "A" -> if (isDarkScheme) Color(0xFF141B2D) else Color(0xFFF3EDE6)
                        "C" -> if (isDarkScheme) Color(0xFF101012) else Color(0xFFEDEEF0)
                        else -> MaterialTheme.colorScheme.background
                    }
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .background(rootBg, RoundedCornerShape(32.dp))
                            .padding(12.dp),
                    ) {
                    Column {
                    if (designVariant == "B") {
                        Text(
                            if (heroDevices.isEmpty()) "Looking…" else "Ready",
                            fontSize = 52.sp,
                            fontWeight = FontWeight.ExtraBold,
                            color = MaterialTheme.colorScheme.onBackground,
                        )
                        Text(
                            if (heroDevices.isEmpty()) {
                                "Make sure your other device is open."
                            } else {
                                "$heroDeviceName is here. Tap it below."
                            },
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(14.dp))
                    }
                    if (designVariant == "C") {
                        Surface(
                            shape = RoundedCornerShape(28.dp),
                            shadowElevation = 4.dp,
                            color = MaterialTheme.colorScheme.surface,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(
                                Modifier.padding(20.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                            ) {
                                Text(
                                    "EasyTransfer",
                                    style = MaterialTheme.typography.titleLarge,
                                )
                                Spacer(Modifier.height(14.dp))
                                DeviceArt(
                                    left = "phone",
                                    right = heroDevices.firstOrNull()
                                        ?.let { deviceKind(it.label) } ?: "laptop",
                                    leftLabel = "This phone",
                                    rightLabel = heroDeviceName,
                                )
                                Spacer(Modifier.height(16.dp))
                                Box(
                                    Modifier
                                        .fillMaxWidth()
                                        .height(5.dp)
                                        .background(
                                            MaterialTheme.colorScheme.surfaceVariant,
                                            RoundedCornerShape(999.dp),
                                        ),
                                ) {
                                    Box(
                                        Modifier
                                            .fillMaxWidth(if (heroDevices.isEmpty()) 0.15f else 1f)
                                            .height(5.dp)
                                            .background(
                                                Color(0xFF22C55E),
                                                RoundedCornerShape(999.dp),
                                            ),
                                    )
                                }
                                Spacer(Modifier.height(8.dp))
                                Text(
                                    if (heroDevices.isEmpty()) {
                                        "Looking for your other device…"
                                    } else {
                                        "$heroDeviceName is here."
                                    },
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        Spacer(Modifier.height(14.dp))
                    }
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        shadowElevation = 6.dp,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                    Column(
                        Modifier
                            .background(Brush.linearGradient(sendCardColors))
                            .padding(20.dp),
                    ) {
                    Text("Send", style = MaterialTheme.typography.headlineMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Tap your laptop, then pick a file. That’s it.",
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Spacer(Modifier.height(12.dp))
                    val sendDevices = discovered +
                        recentPeers.filter { r -> discovered.none { it.address == r.address } }
                    if (sendDevices.isEmpty()) {
                        RadarPulse()
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Looking for devices near you. Make sure both are on the same Wi-Fi.",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = {
                                val intent = Intent(context, TransferService::class.java).apply {
                                    action = TransferService.ACTION_DISCOVER
                                }
                                ContextCompat.startForegroundService(context, intent)
                            },
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Look again") }
                    } else {
                        sendDevices.forEach { p ->
                            val selected = peer == p.address
                            val name = p.label.substringBefore(" (").ifBlank { p.label }
                            DeviceCardRow(
                                kind = deviceKind(p.label),
                                name = name,
                                sub = if (selected) "Selected" else "Ready",
                                selected = selected,
                                onClick = { tapDeviceSend(p) },
                            )
                            Spacer(Modifier.height(8.dp))
                        }
                    }
                    if (queuedFiles.isNotEmpty()) {
                        Text(
                            "Ready to send: ${queuedFiles.joinToString(", ") { it.name }}",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(8.dp))
                    }
                    Text(
                        "The file sends as soon as you pick it. If sending stops, tap your " +
                            "laptop again — it continues where it stopped.",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Spacer(Modifier.height(16.dp))
                    if (designVariant == "C") {
                    Button(
                        onClick = { startQrScan() },
                        modifier = Modifier.fillMaxWidth().height(56.dp),
                        shape = RoundedCornerShape(18.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.surface,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        ),
                    ) { Text("Scan a code") }
                    }
                    if (hotspotSsid.isNotBlank() && designVariant != "B") {
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = { requestJoinHotspot() },
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                            shape = RoundedCornerShape(18.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.surface,
                                contentColor = MaterialTheme.colorScheme.onSurface,
                            ),
                        ) { Text("Join laptop hotspot") }
                        Text(
                            "Fastest when your laptop is right here. No router in between.",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                    simpleProgress()
                    }
                    }
                    Spacer(Modifier.height(16.dp))
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        shadowElevation = 6.dp,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                    Column(
                        Modifier
                            .background(Brush.linearGradient(recvCardColors))
                            .padding(20.dp),
                    ) {
                    Text("Receive", style = MaterialTheme.typography.headlineMedium)
                    Spacer(Modifier.height(12.dp))
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = if (lanReceiving) {
                            Color(0xFF22C55E).copy(alpha = 0.16f)
                        } else {
                            MaterialTheme.colorScheme.surfaceVariant
                        },
                    ) {
                        Text(
                            if (lanReceiving) "● Ready. Waiting for files."
                            else "○ Not ready yet",
                            style = MaterialTheme.typography.titleMedium,
                            color = if (lanReceiving) {
                                Color(0xFF22C55E)
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        if (lanReceiving) "Files come here on their own. Nothing to tap."
                        else "Tap the button below. Then send from your laptop.",
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Spacer(Modifier.height(12.dp))
                    if (!lanReceiving) {
                        Button(
                            onClick = {
                                val dir = File(context.filesDir, "incoming").apply { mkdirs() }
                                val intent = Intent(context, TransferService::class.java).apply {
                                    action = TransferService.ACTION_SERVE
                                    putExtra(TransferService.EXTRA_DIR, dir.absolutePath)
                                }
                                ContextCompat.startForegroundService(context, intent)
                                lanReceiving = true
                                log("ready to receive")
                            },
                            modifier = Modifier.fillMaxWidth().height(64.dp),
                            shape = RoundedCornerShape(18.dp),
                        ) { Text("Be ready to receive", style = MaterialTheme.typography.titleMedium) }
                    } else {
                        Button(
                            onClick = {
                                context.stopService(
                                    Intent(context, TransferService::class.java),
                                )
                                lanReceiving = false
                                log("stopped waiting for files")
                            },
                            modifier = Modifier.fillMaxWidth().height(64.dp),
                            shape = RoundedCornerShape(18.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.surface,
                                contentColor = MaterialTheme.colorScheme.onSurface,
                            ),
                        ) { Text("Stop waiting for files", style = MaterialTheme.typography.titleMedium) }
                    }
                    Spacer(Modifier.height(12.dp))
                    Text("Files go to: $receiveFolder", style = MaterialTheme.typography.bodyLarge)
                    }
                    }
                    Spacer(Modifier.height(16.dp))
                    if (designVariant == "A") {
                        val barTarget = heroDevices.firstOrNull { it.address == peer }
                            ?: heroDevices.firstOrNull()
                        Button(
                            onClick = {
                                if (barTarget != null) tapDeviceSend(barTarget) else startQrScan()
                            },
                            modifier = Modifier.fillMaxWidth().height(60.dp),
                            shape = RoundedCornerShape(16.dp),
                        ) {
                            Text(
                                if (barTarget == null) {
                                    "Scan a code to send"
                                } else {
                                    "Send a file to ${barTarget.label.substringBefore(" (")}"
                                },
                                style = MaterialTheme.typography.titleMedium,
                            )
                        }
                        Spacer(Modifier.height(12.dp))
                    }
                    if (designVariant == "B") {
                        Row(Modifier.fillMaxWidth()) {
                            Surface(
                                onClick = {
                                    if (hotspotSsid.isNotBlank()) requestJoinHotspot() else startQrScan()
                                },
                                shape = RoundedCornerShape(22.dp),
                                shadowElevation = 4.dp,
                                color = MaterialTheme.colorScheme.surface,
                                modifier = Modifier.weight(1f),
                            ) {
                                Column(Modifier.padding(16.dp)) {
                                    IconTile("hotspot", size = 24, tile = 48)
                                    Spacer(Modifier.height(8.dp))
                                    Text("Hotspot", style = MaterialTheme.typography.titleMedium)
                                    Text(
                                        if (hotspotSsid.isNotBlank()) "Join your laptop's" else "Scan its code",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                            Spacer(Modifier.size(12.dp))
                            Surface(
                                onClick = { screen = "far" },
                                shape = RoundedCornerShape(22.dp),
                                shadowElevation = 4.dp,
                                color = MaterialTheme.colorScheme.surface,
                                modifier = Modifier.weight(1f),
                            ) {
                                Column(Modifier.padding(16.dp)) {
                                    IconTile("globe", size = 24, tile = 48)
                                    Spacer(Modifier.height(8.dp))
                                    Text("Far away", style = MaterialTheme.typography.titleMedium)
                                    Text(
                                        "Send over the internet",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                        Spacer(Modifier.height(14.dp))
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            Surface(
                                shape = RoundedCornerShape(999.dp),
                                color = MaterialTheme.colorScheme.surface,
                                shadowElevation = 8.dp,
                            ) {
                                Row(Modifier.padding(8.dp)) {
                                    TextButton(onClick = { startQrScan() }) { Text("Scan a code") }
                                    TextButton(onClick = { screen = "far" }) { Text("Far away") }
                                    TextButton(onClick = { advanced = true }) { Text("Advanced") }
                                }
                            }
                        }
                    } else {
                        DeviceCardRow(
                            kind = "globe",
                            name = "Far away?",
                            sub = "Send over the internet — show a code, no typing",
                            selected = false,
                            onClick = { screen = "far" },
                        )
                    }
                    Spacer(Modifier.height(20.dp))
                    Text("Look", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "Same screens either way.",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Spacer(Modifier.height(8.dp))
                    appearancePicker()
                    }
                    }
                }
                "far" -> {
                    TextButton(onClick = { screen = "home" }) {
                        EtIcon("chevron", size = 20)
                        Text("Home")
                    }
                    Text("Far away", style = MaterialTheme.typography.headlineMedium)
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "No typing here. Show a code or scan one, pick a file, tap Send.",
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Spacer(Modifier.height(16.dp))
                    if (signalingUrl.isBlank()) {
                        Text(
                            "Internet sending needs a one-time setup. Tap below, then come back here — after that it is just codes and buttons.",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = { advanced = true },
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Open one-time setup") }
                    } else {
                        Text("Receive from far away", style = MaterialTheme.typography.titleMedium)
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = { generateWanQrPairing() },
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Show a code for the other device") }
                        if (wanQrBitmap != null) {
                            Spacer(Modifier.height(12.dp))
                            Image(
                                bitmap = wanQrBitmap,
                                contentDescription = "Code for the other device to scan",
                                modifier = Modifier.size(220.dp),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = {
                                val dir = File(context.filesDir, "incoming").apply { mkdirs() }
                                startDirectServeService(
                                    context, dir.absolutePath,
                                    signalingUrl.trim(), wanRoomHex.trim(), wanSecretHex.trim(),
                                )
                                log("ready far receive")
                            },
                            enabled = wanRoomHex.isNotBlank() && wanSecretHex.isNotBlank() && !wanReceiving,
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Be ready to receive from far away") }
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = {
                                stopWanServeService(context)
                                log("far receive stop requested")
                            },
                            enabled = wanReceiving,
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Stop waiting") }
                        Spacer(Modifier.height(16.dp))
                        Text("Send to far away", style = MaterialTheme.typography.titleMedium)
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Scan the code on the other device, then pick a file.",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(8.dp))
                        Button(
                            onClick = { startQrScan() },
                            modifier = Modifier.fillMaxWidth().height(56.dp),
                        ) { Text("Scan a code") }
                        if (wanRoomHex.isNotBlank() && wanSecretHex.isNotBlank()) {
                            Spacer(Modifier.height(8.dp))
                            Button(
                                onClick = { farPicker.launch(arrayOf("*/*")) },
                                enabled = !sending,
                                modifier = Modifier.fillMaxWidth().height(56.dp),
                            ) { Text("Choose a file to send far away") }
                        }
                    }
                    simpleProgress()
                }

            }
        } else {
        TextButton(onClick = { advanced = false }) { Text("‹ Back to simple") }
        Text("Look", style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(8.dp))
        appearancePicker()
        Spacer(Modifier.height(16.dp))
        Text("EasyTransfer", style = MaterialTheme.typography.headlineMedium)
        Text(
            "Advanced tools — every setting, in one place.",
            style = MaterialTheme.typography.bodyMedium
        )
        Spacer(Modifier.height(16.dp))
        OutlinedTextField(
            value = peer,
            onValueChange = { value ->
                peer = value
                // Manual edits invalidate any pinned cert fingerprint.
                setExpectedFp(context, null)
            },
            label = { Text("Peer (PC ip:port)") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(12.dp))
        if (discovered.isEmpty()) {
            Text("No peers yet — tap Discover peers", style = MaterialTheme.typography.bodyMedium)
        } else {
            Text("Discovered peers:", style = MaterialTheme.typography.titleSmall)
            Spacer(Modifier.height(4.dp))
            discovered.forEach { p ->
                Button(onClick = {
                    peer = p.address
                    setExpectedFp(context, p.fingerprint)
                    rememberPeer(p)
                    log(
                        "peer selected: ${p.label} -> ${p.address}" +
                            if (p.fingerprint.isNotBlank()) " fp=${p.fingerprint.take(8)}" else ""
                    )
                }) { Text("${p.label} · ${p.address}") }
                Spacer(Modifier.height(4.dp))
            }
        }
        Button(
            onClick = {
                val intent = Intent(context, TransferService::class.java).apply {
                    action = TransferService.ACTION_DISCOVER
                }
                ContextCompat.startForegroundService(context, intent)
                log("discovery requested (service)")
            }
        ) { Text("Discover peers") }
        Spacer(Modifier.height(8.dp))
        Button(onClick = { startQrScan() }) { Text("Scan a code") }
        if (transferProgress >= 0f) {
            Spacer(Modifier.height(12.dp))
            LinearProgressIndicator(
                progress = { transferProgress },
                modifier = Modifier.fillMaxWidth()
            )
            Spacer(Modifier.height(4.dp))
            Text(serviceStatus, style = MaterialTheme.typography.bodyMedium)
        }
        Spacer(Modifier.height(16.dp))
        Text("WAN (over the internet)", style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = signalingUrl,
            onValueChange = { signalingUrl = it; persistWanPrefs() },
            label = { Text("Signaling URL (wss://…)") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        Text("Typed pairing (for receiving — show it to the sender):", style = MaterialTheme.typography.bodyMedium)
        Spacer(Modifier.height(4.dp))
        Button(
            onClick = {
                scope.launch(Dispatchers.IO) {
                    try {
                        val rec = generateTypedPairing()
                        typedDigitsDisplay = rec.digits
                        typedPhraseDisplay = rec.phrase
                        wanRoomHex = rec.roomHex
                        wanSecretHex = rec.secretHex
                        persistWanPrefs()
                        log("WAN typed pairing generated: room ${rec.roomHex}")
                    } catch (t: Throwable) {
                        log("WAN typed pairing failed: ${t.message}")
                    }
                }
            }
        ) { Text("Generate typed code") }
        if (typedDigitsDisplay.isNotBlank()) {
            Spacer(Modifier.height(8.dp))
            Text(typedDigitsDisplay, style = MaterialTheme.typography.headlineMedium)
        }
        if (typedPhraseDisplay.isNotBlank()) {
            Text(typedPhraseDisplay, style = MaterialTheme.typography.headlineMedium)
        }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                scope.launch(Dispatchers.IO) {
                    try {
                        val rs = newRoomSecret()
                        wanRoomHex = rs.roomHex
                        wanSecretHex = rs.secretHex
                        persistWanPrefs()
                        val payload = JSONObject().apply {
                            put("v", 2)
                            put("name", TransferService.deviceAlias(context))
                            put("room", rs.roomHex)
                            put("secret", rs.secretHex)
                            put("pk", devicePublicKeyB64())
                            put("fp", deviceFingerprint())
                            put("sig_url", signalingUrl)
                        }.toString()
                        wanQrPayload = payload
                        log("WAN QR pairing generated: room ${rs.roomHex}")
                    } catch (t: Throwable) {
                        log("WAN QR pairing failed: ${t.message}")
                    }
                }
            }
        ) { Text("Generate QR pairing") }
        if (wanQrBitmap != null) {
            Spacer(Modifier.height(8.dp))
            Image(
                bitmap = wanQrBitmap,
                contentDescription = "WAN pairing QR code",
                modifier = Modifier.size(220.dp)
            )
        }
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = wanRoomHex,
            onValueChange = { wanRoomHex = it; persistWanPrefs() },
            label = { Text("WAN room hex") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = wanSecretHex,
            onValueChange = { wanSecretHex = it; persistWanPrefs() },
            label = { Text("WAN secret hex") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val dir = File(context.filesDir, "incoming").apply { mkdirs() }
                startWanServeService(
                    context, dir.absolutePath,
                    signalingUrl.trim(), wanRoomHex.trim(), wanSecretHex.trim()
                )
                log("WAN receive requested (room ${wanRoomHex.trim()})")
            },
            enabled = signalingUrl.isNotBlank() && wanRoomHex.isNotBlank() &&
                wanSecretHex.isNotBlank() && !wanReceiving
        ) { Text("Start WAN receive") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val dir = File(context.filesDir, "incoming").apply { mkdirs() }
                startDirectServeService(
                    context, dir.absolutePath,
                    signalingUrl.trim(), wanRoomHex.trim(), wanSecretHex.trim()
                )
                log("Direct receive requested (room ${wanRoomHex.trim()})")
            },
            enabled = signalingUrl.isNotBlank() && wanRoomHex.isNotBlank() &&
                wanSecretHex.isNotBlank() && !wanReceiving
        ) { Text("Start direct receive") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                stopWanServeService(context)
                log("WAN receive stop requested")
            },
            enabled = wanReceiving
        ) { Text("Stop WAN receive") }
        Spacer(Modifier.height(12.dp))
        Text("Send over WAN", style = MaterialTheme.typography.titleSmall)
        Text(
            "Typed code shown on the other device (digits + phrase), or use the room/secret hex above:",
            style = MaterialTheme.typography.bodySmall
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = typedDigits,
            onValueChange = { typedDigits = it },
            label = { Text("Typed digits") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = typedPhrase,
            onValueChange = { typedPhrase = it },
            label = { Text("Typed phrase") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val (room, secret) = typedPairingHex(typedDigits, typedPhrase)
                wanRoomHex = room
                wanSecretHex = secret
                persistWanPrefs()
                // Typed/manual pairing: TOFU (no pinned fingerprint).
                setExpectedFp(context, null)
                log("WAN typed code applied: room $room")
            },
            enabled = typedDigits.isNotBlank() && typedPhrase.isNotBlank()
        ) { Text("Use typed code") }
        Spacer(Modifier.height(8.dp))
        if (queuedFiles.isNotEmpty()) {
            Text(
                "WAN queue (${queuedFiles.size}): ${queuedFiles.joinToString(", ") { it.name }}",
                style = MaterialTheme.typography.bodySmall
            )
            Spacer(Modifier.height(8.dp))
        }
        Button(
            onClick = { wanPicker.launch(arrayOf("*/*")) },
            enabled = !sending
        ) { Text("Pick file (queue for WAN)") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val typed = typedDigits.isNotBlank() && typedPhrase.isNotBlank()
                val (room, secret) = if (typed) {
                    typedPairingHex(typedDigits, typedPhrase)
                } else {
                    wanRoomHex.trim() to wanSecretHex.trim()
                }
                if (typed) {
                    wanRoomHex = room
                    wanSecretHex = secret
                    persistWanPrefs()
                    // Typed/manual pairing: TOFU (no pinned fingerprint).
                    setExpectedFp(context, null)
                }
                val paths = queuedFiles.map { it.absolutePath }
                startWanSendService(
                    context, paths, signalingUrl.trim(), room, secret,
                    // QR-scanned pairings pin fp via the expected_fp pref;
                    // typed/manual pairings are TOFU (null).
                    if (typed) null else expectedFp(context)
                )
                log("WAN send queued: ${paths.size} file(s) -> room $room")
            },
            enabled = queuedFiles.isNotEmpty() && signalingUrl.isNotBlank() && !wanSending &&
                ((typedDigits.isNotBlank() && typedPhrase.isNotBlank()) ||
                    (wanRoomHex.isNotBlank() && wanSecretHex.isNotBlank()))
        ) { Text("Send over WAN") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val typed = typedDigits.isNotBlank() && typedPhrase.isNotBlank()
                val (room, secret) = if (typed) {
                    typedPairingHex(typedDigits, typedPhrase)
                } else {
                    wanRoomHex.trim() to wanSecretHex.trim()
                }
                if (typed) {
                    wanRoomHex = room
                    wanSecretHex = secret
                    persistWanPrefs()
                    // Typed/manual pairing: TOFU (no pinned fingerprint).
                    setExpectedFp(context, null)
                }
                val paths = queuedFiles.map { it.absolutePath }
                startDirectSendService(
                    context, paths, signalingUrl.trim(), room, secret,
                    if (typed) null else expectedFp(context)
                )
                log("Direct send queued: ${paths.size} file(s) -> room $room")
            },
            enabled = queuedFiles.isNotEmpty() && signalingUrl.isNotBlank() && !wanSending &&
                ((typedDigits.isNotBlank() && typedPhrase.isNotBlank()) ||
                    (wanRoomHex.isNotBlank() && wanSecretHex.isNotBlank()))
        ) { Text("Send direct") }
        Spacer(Modifier.height(12.dp))
        Text("Receive folder: $receiveFolder", style = MaterialTheme.typography.bodyMedium)
        Spacer(Modifier.height(8.dp))
        Button(onClick = { treePicker.launch(null) }) { Text("Choose receive folder") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val dir = File(context.filesDir, "incoming").apply { mkdirs() }
                val intent = Intent(context, TransferService::class.java).apply {
                    action = TransferService.ACTION_SERVE
                    putExtra(TransferService.EXTRA_DIR, dir.absolutePath)
                }
                ContextCompat.startForegroundService(context, intent)
                log("receive requested (service, :53317)")
            }
        ) { Text("Receive (serve :53317)") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = { picker.launch(arrayOf("*/*")) },
            enabled = !sending
        ) { Text("Pick file & send") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                prepareAndQueueSend(
                    work = {
                        withContext(Dispatchers.IO) { generateTestFile(context) }
                            .also { log("generated ${it.name} (${it.length()} bytes)") }
                    },
                    label = "generated"
                )
            },
            enabled = !sending
        ) { Text("Send generated ${TEST_FILE_MB} MB test file") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                val intent = Intent(context, TransferService::class.java).apply {
                    action = TransferService.ACTION_CANCEL
                }
                ContextCompat.startForegroundService(context, intent)
                log("cancel requested")
            }
        ) { Text("Cancel transfer") }
        Spacer(Modifier.height(8.dp))
        Button(
            onClick = {
                context.stopService(Intent(context, TransferService::class.java))
                log("service stop requested (in-flight Rust call may finish first)")
            }
        ) { Text("Stop service") }
        if (sending) {
            Spacer(Modifier.height(12.dp))
            Row {
                CircularProgressIndicator()
                Text("  Preparing…", style = MaterialTheme.typography.bodyMedium)
            }
        }
        Spacer(Modifier.height(16.dp))
        Text("Log", style = MaterialTheme.typography.titleMedium)
        Text(
            logLines.joinToString("\n"),
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(16.dp))
        Text("Connection methods", style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(8.dp))
        Text(
            "• Hotspot direct (fastest, same room): tap \"Turn on hotspot\" on the " +
                "PC, then join its network here (type it, or Scan QR above). No " +
                "router in the path.",
            style = MaterialTheme.typography.bodySmall
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = hotspotSsid,
            onValueChange = { hotspotSsid = it; persistHotspotPrefs() },
            label = { Text("Laptop hotspot network (SSID)") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = hotspotPass,
            onValueChange = { hotspotPass = it; persistHotspotPrefs() },
            label = { Text("Hotspot password") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(8.dp))
        Button(onClick = { requestJoinHotspot() }) { Text("Join laptop hotspot") }
        Spacer(Modifier.height(4.dp))
        Button(
            onClick = {
                try {
                    context.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS))
                } catch (t: Throwable) {
                    log("Wi-Fi settings open failed: ${t.message}")
                }
            }
        ) { Text("Open Wi-Fi settings instead") }
        Spacer(Modifier.height(8.dp))
        Text(
            "• Same Wi-Fi (default): Phone and PC on the same Wi-Fi/LAN — tap " +
                "Discover peers above; discovery is automatic.",
            style = MaterialTheme.typography.bodySmall
        )
        Spacer(Modifier.height(4.dp))
        Text(
            "• Anywhere / mobile data: Set the signaling URL and pair by room + secret " +
                "(or scan QR) in the WAN section above — works across networks incl. mobile data.",
            style = MaterialTheme.typography.bodySmall
        )
        }
    }
    }
    }

    // Receive confirmation prompt (engine blocks on the bridge latch).
    val prompt by PreparePromptBridge.pending.collectAsState()
    prompt?.let { p ->
        var remember by remember(p.request.transferId) { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = { PreparePromptBridge.answer(false, remember = false) },
            title = { Text("Receive files?") },
            text = {
                Column {
                    val who = p.request.senderAlias.ifBlank { "unknown device" }
                    val via = if (p.request.via == "wan") " · via WAN" else ""
                    Text("$who wants to send you files$via.")
                    Spacer(Modifier.height(8.dp))
                    p.request.files.forEach { f ->
                        Text("• ${f.name} — ${String.format(Locale.US, "%.1f", f.size.toDouble() / 1_000_000.0)} MB")
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "${String.format(Locale.US, "%.1f", p.request.totalBytes.toDouble() / 1_000_000.0)} MB in total. " +
                            "Files go to the folder you chose. If nobody taps, this goes away in 2 minutes."
                    )
                    Row {
                        Checkbox(checked = remember, onCheckedChange = { remember = it })
                        Text("Always receive from this device")
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { PreparePromptBridge.answer(true, remember = remember) }) {
                    Text("Yes, receive")
                }
            },
            dismissButton = {
                TextButton(onClick = { PreparePromptBridge.answer(false, remember = false) }) {
                    Text("No")
                }
            }
        )
    }
}

/**
 * Parse a standard Wi-Fi join QR (`WIFI:T:WPA;S:<ssid>;P:<pass>;;`, as
 * shown by the PC's one-click hotspot card) into (ssid, passphrase).
 * Backslash-escaped separators (`\;`, `\,`, `\:`…) inside fields are
 * honored. Returns null for non-WIFI payloads or a missing/blank S.
 */
private fun parseWifiQr(raw: String): Pair<String, String>? {
    if (!raw.startsWith("WIFI:")) return null
    val body = raw.removePrefix("WIFI:")
    val tokens = mutableListOf<String>()
    val current = StringBuilder()
    var escaped = false
    for (ch in body) {
        when {
            escaped -> { current.append(ch); escaped = false }
            ch == '\\' -> escaped = true
            ch == ';' -> { tokens.add(current.toString()); current.clear() }
            else -> current.append(ch)
        }
    }
    if (escaped) current.append('\\')
    if (current.isNotEmpty()) tokens.add(current.toString())
    var ssid = ""
    var pass = ""
    for (token in tokens) {
        val idx = token.indexOf(':')
        if (idx <= 0) continue
        when (token.substring(0, idx)) {
            "S" -> ssid = token.substring(idx + 1)
            "P" -> pass = token.substring(idx + 1)
        }
    }
    return if (ssid.isNotBlank()) ssid to pass else null
}

/**
 * Derive WAN room/secret hex for SENDING with a typed code shown on the
 * other device. MUST match the engine's typed-pairing derivation and
 * phrase normalization (FFI `generateTypedPairing`): roomHex is the hex
 * of the digits' ASCII bytes and secretHex is the hex of the normalized
 * phrase's ASCII bytes, where normalization lowercases the phrase and
 * joins words split on whitespace/'-'/'_'/',' with '-'. There is no FFI
 * export for this derivation, so keep this helper in sync with the engine.
 */
private fun typedPairingHex(digits: String, phrase: String): Pair<String, String> {
    val normalized = phrase.lowercase(Locale.US)
        .split(Regex("[\\s\\-_,]+")).filter { it.isNotEmpty() }.joinToString("-")
    fun hex(s: String): String =
        s.toByteArray(Charsets.US_ASCII).joinToString("") { "%02x".format(it.toInt() and 0xff) }
    return hex(digits.trim()) to hex(normalized)
}

private fun generateQrBitmap(payload: String): ImageBitmap? = try {
    val hints = mapOf(
        EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
        EncodeHintType.CHARACTER_SET to "UTF-8"
    )
    val matrix = QRCodeWriter().encode(payload, BarcodeFormat.QR_CODE, 512, 512, hints)
    val bitmap = Bitmap.createBitmap(512, 512, Bitmap.Config.ARGB_8888)
    for (x in 0 until 512) {
        for (y in 0 until 512) {
            bitmap.setPixel(
                x, y,
                if (matrix[x, y]) android.graphics.Color.BLACK else android.graphics.Color.WHITE
            )
        }
    }
    bitmap.asImageBitmap()
} catch (t: Throwable) {
    null
}

private fun sharedStreamUri(intent: Intent?): Uri? {
    if (intent?.action != Intent.ACTION_SEND) return null
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
    } else {
        @Suppress("DEPRECATION")
        intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri
    }
}

private fun safFolderLabel(context: Context): String {
    val uriStr = context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)
        .getString(TransferService.KEY_SAF_TREE, null) ?: return "App folder (files/incoming)"
    return try {
        DocumentFile.fromTreeUri(context, Uri.parse(uriStr))?.name ?: "custom folder"
    } catch (t: Throwable) {
        "custom folder"
    }
}

private fun generateTestFile(context: Context): File {
    val file = File(context.cacheDir, TEST_FILE_NAME)
    val buf = ByteArray(64 * 1024)
    val total = TEST_FILE_MB * 1024 * 1024
    file.outputStream().buffered().use { out ->
        var filled = 0
        while (filled < total) {
            for (i in buf.indices) {
                buf[i] = (((filled + i) * 31) % 251).toByte()
            }
            out.write(buf)
            filled += buf.size
        }
    }
    return file
}

private fun copyPicked(context: Context, uri: Uri): File {
    val name = displayName(context, uri).replace(Regex("[^A-Za-z0-9._-]"), "_")
    val safeName = name.ifBlank { "picked.bin" }
    val dest = File(context.cacheDir, safeName)
    val input = context.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("cannot open picked file")
    input.use { ins -> dest.outputStream().use { outs -> ins.copyTo(outs) } }
    return dest
}

private fun displayName(context: Context, uri: Uri): String {
    var name: String? = null
    context.contentResolver.query(uri, null, null, null, null)?.use { cursor ->
        val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (idx >= 0 && cursor.moveToFirst()) {
            name = cursor.getString(idx)
        }
    }
    return name ?: uri.lastPathSegment ?: "picked.bin"
}
