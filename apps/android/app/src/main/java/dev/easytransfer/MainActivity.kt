package dev.easytransfer

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.drawable.ColorDrawable
import android.view.WindowManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.net.wifi.WifiNetworkSpecifier
import android.content.ContentUris
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.os.storage.StorageManager
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Size
import android.webkit.MimeTypeMap
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.border
import androidx.compose.foundation.Image
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.roundToInt
import kotlin.math.sqrt
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.animation.core.Animatable
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ScrollState
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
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
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** Unwrap a Compose context to its Activity (LocalContext may be a
 *  ContextThemeWrapper, where a direct cast silently fails). */
private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}

/**
 * Blend two schemes color-by-color for the Light<->Dark fade, so
 * the whole app cross-fades instead of snapping in one frame.
 */
private fun blendColorSchemes(
    light: ColorScheme,
    dark: ColorScheme,
    fraction: Float,
): ColorScheme {
    if (fraction <= 0f) return light
    if (fraction >= 1f) return dark
    fun c(a: Color, b: Color) = lerp(a, b, fraction)
    return lightColorScheme(
        primary = c(light.primary, dark.primary),
        onPrimary = c(light.onPrimary, dark.onPrimary),
        primaryContainer = c(light.primaryContainer, dark.primaryContainer),
        onPrimaryContainer = c(light.onPrimaryContainer, dark.onPrimaryContainer),
        secondary = c(light.secondary, dark.secondary),
        onSecondary = c(light.onSecondary, dark.onSecondary),
        secondaryContainer = c(light.secondaryContainer, dark.secondaryContainer),
        onSecondaryContainer = c(light.onSecondaryContainer, dark.onSecondaryContainer),
        tertiary = c(light.tertiary, dark.tertiary),
        onTertiary = c(light.onTertiary, dark.onTertiary),
        tertiaryContainer = c(light.tertiaryContainer, dark.tertiaryContainer),
        onTertiaryContainer = c(light.onTertiaryContainer, dark.onTertiaryContainer),
        background = c(light.background, dark.background),
        onBackground = c(light.onBackground, dark.onBackground),
        surface = c(light.surface, dark.surface),
        onSurface = c(light.onSurface, dark.onSurface),
        surfaceVariant = c(light.surfaceVariant, dark.surfaceVariant),
        onSurfaceVariant = c(light.onSurfaceVariant, dark.onSurfaceVariant),
        outline = c(light.outline, dark.outline),
        outlineVariant = c(light.outlineVariant, dark.outlineVariant),
        scrim = c(light.scrim, dark.scrim),
        inverseSurface = c(light.inverseSurface, dark.inverseSurface),
        inverseOnSurface = c(light.inverseOnSurface, dark.inverseOnSurface),
        inversePrimary = c(light.inversePrimary, dark.inversePrimary),
        error = c(light.error, dark.error),
        onError = c(light.onError, dark.onError),
        errorContainer = c(light.errorContainer, dark.errorContainer),
        onErrorContainer = c(light.onErrorContainer, dark.onErrorContainer),
        surfaceDim = c(light.surfaceDim, dark.surfaceDim),
        surfaceBright = c(light.surfaceBright, dark.surfaceBright),
        surfaceContainerLowest = c(light.surfaceContainerLowest, dark.surfaceContainerLowest),
        surfaceContainerLow = c(light.surfaceContainerLow, dark.surfaceContainerLow),
        surfaceContainer = c(light.surfaceContainer, dark.surfaceContainer),
        surfaceContainerHigh = c(light.surfaceContainerHigh, dark.surfaceContainerHigh),
        surfaceContainerHighest = c(light.surfaceContainerHighest, dark.surfaceContainerHighest),
    )
}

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
            // Nothing OS palette: strict monochrome (warm off-white
            // Light ground with white widget surfaces / pure black
            // Dark) with red as the only accent — recording-light
            // red, used sparingly (tertiary). The grey scale carries
            // the hierarchy: primary ink, then muted secondary.
            val nothingRed = Color(0xFFD71921)
            val lightScheme = remember {
                lightColorScheme(
                    primary = Color(0xFF111111),
                    onPrimary = Color.White,
                    primaryContainer = Color.White,
                    onPrimaryContainer = Color(0xFF111111),
                    secondary = Color(0xFF63615A),
                    onSecondary = Color.White,
                    tertiary = nothingRed,
                    background = Color(0xFFF4F3EF),
                    onBackground = Color(0xFF111111),
                    surface = Color.White,
                    onSurface = Color(0xFF111111),
                    surfaceVariant = Color(0xFFEAE8E1),
                    onSurfaceVariant = Color(0xFF63615A),
                    outline = Color(0xFFDCD9D0),
                    error = nothingRed,
                )
            }
            val darkScheme = remember {
                darkColorScheme(
                    primary = Color.White,
                    onPrimary = Color.Black,
                    primaryContainer = Color(0xFF171717),
                    onPrimaryContainer = Color.White,
                    secondary = Color(0xFFADADAD),
                    onSecondary = Color.Black,
                    tertiary = nothingRed,
                    background = Color.Black,
                    onBackground = Color.White,
                    surface = Color(0xFF0A0A0A),
                    onSurface = Color.White,
                    surfaceVariant = Color(0xFF171717),
                    onSurfaceVariant = Color(0xFFADADAD),
                    outline = Color(0xFF2A2A2A),
                    error = Color(0xFFFF453A),
                )
            }
            // Light<->Dark cross-fades over ~600ms — every role
            // blends together instead of snapping in one frame.
            // Instant when the system animator scale is 0 (reduced
            // motion), matching the rest of the app's motion rules.
            val reduceThemeFade = remember {
                try {
                    Settings.Global.getFloat(
                        contentResolver,
                        Settings.Global.ANIMATOR_DURATION_SCALE,
                        1f,
                    ) == 0f
                } catch (t: Throwable) {
                    false
                }
            }
            val themeFraction by animateFloatAsState(
                targetValue = if (dark) 1f else 0f,
                animationSpec = tween(
                    if (reduceThemeFade) 0 else 600,
                    easing = FastOutSlowInEasing,
                ),
                label = "themeFade",
            )
            val scheme = remember(lightScheme, darkScheme, themeFraction) {
                blendColorSchemes(lightScheme, darkScheme, themeFraction)
            }
            val darkMid = themeFraction >= 0.5f
            // Status bar icons follow the scheme (dark icons on the
            // white Light ground, light icons on pure black Dark).
            androidx.compose.runtime.SideEffect {
                val controller = androidx.core.view.WindowCompat.getInsetsController(
                    window, window.decorView,
                )
                controller.isAppearanceLightStatusBars = !darkMid
                controller.isAppearanceLightNavigationBars = !darkMid
                window.statusBarColor = android.graphics.Color.TRANSPARENT
                window.navigationBarColor = android.graphics.Color.TRANSPARENT
            }
            MaterialTheme(colorScheme = scheme, typography = EasyTypography) {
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

/**
 * Geist (all UI text) + Doto (dot-matrix titles/numbers/wordmark only).
 * Both are variable fonts loaded via FontVariation (API 26+, our
 * minSdk): Geist's wght axis; Doto's wght + ROND 100 for round dots
 * like Nothing's NDot circles. OFL license texts ship in
 * assets/fonts/ (geist_ofl.txt, doto_ofl.txt).
 */
@OptIn(ExperimentalTextApi::class)
private val GeistFamily = FontFamily(
    Font(
        R.font.geist_variable, FontWeight.Normal,
        variationSettings = FontVariation.Settings(FontVariation.weight(400)),
    ),
    Font(
        R.font.geist_variable, FontWeight.Medium,
        variationSettings = FontVariation.Settings(FontVariation.weight(500)),
    ),
    Font(
        R.font.geist_variable, FontWeight.SemiBold,
        variationSettings = FontVariation.Settings(FontVariation.weight(600)),
    ),
    Font(
        R.font.geist_variable, FontWeight.Bold,
        variationSettings = FontVariation.Settings(FontVariation.weight(700)),
    ),
)

@OptIn(ExperimentalTextApi::class)
private val DotoFamily = FontFamily(
    Font(
        R.font.doto_variable, FontWeight.Bold,
        variationSettings = FontVariation.Settings(
            FontWeight.Bold, FontStyle.Normal,
            FontVariation.Setting("ROND", 100f),
        ),
    ),
)

/**
 * Typography: Geist everywhere (Nothing OS 3.0 dropped its dot
 * font from screen titles for readability). Doto — our OFL stand-in
 * for NDot — is set explicitly only for hero moments: the giant
 * SEND/RECEIVE tile words, big ring percentages, the Done word and
 * the wordmark. Doto is only used at >=30sp, where dots read as
 * letters.
 */
private val EasyTypography = Typography(
    displayLarge = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.SemiBold,
        fontSize = 44.sp, lineHeight = 50.sp,
    ),
    headlineLarge = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.SemiBold,
        fontSize = 38.sp, lineHeight = 44.sp,
    ),
    headlineMedium = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.SemiBold,
        fontSize = 30.sp, lineHeight = 36.sp, letterSpacing = (-0.2).sp,
    ),
    headlineSmall = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.SemiBold,
        fontSize = 24.sp, lineHeight = 30.sp,
    ),
    titleLarge = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Medium,
        fontSize = 22.sp, lineHeight = 28.sp,
    ),
    titleMedium = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Medium,
        fontSize = 16.sp, lineHeight = 21.sp,
    ),
    titleSmall = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Medium,
        fontSize = 14.sp, lineHeight = 19.sp,
    ),
    bodyLarge = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Normal,
        fontSize = 16.sp, lineHeight = 23.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Normal,
        fontSize = 14.sp, lineHeight = 20.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Normal,
        fontSize = 12.sp, lineHeight = 17.sp,
    ),
    labelLarge = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp, lineHeight = 20.sp,
    ),
    labelMedium = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Medium,
        fontSize = 12.sp, lineHeight = 16.sp, letterSpacing = 0.5.sp,
    ),
    labelSmall = TextStyle(
        fontFamily = GeistFamily, fontWeight = FontWeight.Medium,
        fontSize = 11.sp, lineHeight = 15.sp, letterSpacing = 0.8.sp,
    ),
)

private const val TEST_FILE_MB = 16
private const val TEST_FILE_NAME = "et-test.bin"

private fun startSendService(
    context: Context, path: String, peer: String, expectedFingerprint: String? = null,
    peerLabel: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_SEND
        putExtra(TransferService.EXTRA_PATH, path)
        putExtra(TransferService.EXTRA_PEER, peer)
        if (!peerLabel.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_PEER_LABEL, peerLabel)
        }
        if (!expectedFingerprint.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_EXPECTED_FP, expectedFingerprint)
        }
    }
    ContextCompat.startForegroundService(context, intent)
}

/** Send several staged files in one engine send (device-screen tap). */
private fun startSendPathsService(
    context: Context, paths: List<String>, peer: String, expectedFingerprint: String? = null,
    peerLabel: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_SEND
        putStringArrayListExtra(TransferService.EXTRA_PATHS, ArrayList(paths))
        putExtra(TransferService.EXTRA_PEER, peer)
        if (!peerLabel.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_PEER_LABEL, peerLabel)
        }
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
    roomHex: String, secretHex: String, expectedFingerprint: String? = null,
    peerLabel: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_WAN_SEND
        putStringArrayListExtra(TransferService.EXTRA_PATHS, ArrayList(paths))
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
        if (!peerLabel.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_PEER_LABEL, peerLabel)
        }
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
    roomHex: String, secretHex: String, expectedFingerprint: String? = null,
    peerLabel: String? = null
) {
    val intent = Intent(context, TransferService::class.java).apply {
        action = TransferService.ACTION_DIRECT_SEND
        putStringArrayListExtra(TransferService.EXTRA_PATHS, ArrayList(paths))
        putExtra(TransferService.EXTRA_SIGNALING_URL, signalingUrl)
        putExtra(TransferService.EXTRA_ROOM_HEX, roomHex)
        putExtra(TransferService.EXTRA_SECRET_HEX, secretHex)
        if (!peerLabel.isNullOrBlank()) {
            putExtra(TransferService.EXTRA_PEER_LABEL, peerLabel)
        }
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
    "image" -> R.drawable.et_image
    "video" -> R.drawable.et_video
    "gear" -> R.drawable.et_gear
    "history" -> R.drawable.et_history
    "download" -> R.drawable.et_receive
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

/** Shared spacing tokens (owner spacing pass): one rhythm for
 *  every screen — 24dp gutters/sections, 20dp before content,
 *  12dp between items and after headers, 8dp title-to-subtitle. */
private val SpaceScreen = 24.dp
// Gap between the status bar and the app content — half the side
// gutter so the header sits close to the top edge.
private val SpaceTop = 12.dp
private val SpaceAfterHeader = 12.dp
private val SpaceTitleToSub = 8.dp
private val SpaceSubToContent = 20.dp
private val SpaceItem = 12.dp
private val SpaceSection = 24.dp
private val ButtonHeight = 56.dp
private val CardPadH = 16.dp
private val CardPadV = 14.dp
private val IconGap = 12.dp

/**
 * Premium shadow system: every raised surface draws two layers behind
 * its shape — a wide, low-opacity ambient shadow and a whisper-quiet
 * contact shadow — in a cool ink-black (Light) or pure black (Dark).
 * Deliberately soft: no tight dark rim, just a diffused lift off the
 * page. Replaces every `Surface(shadowElevation = …)`. API < 28 falls
 * back to the platform elevation shadow (BlurMaskFilter needs
 * hardware-accelerated canvas support introduced in P).
 */
private enum class ShadowTier { Card, Raised, Dialog }

private data class ShadowSpec(
    val ambientAlpha: Float,
    val ambientBlur: Float,
    val ambientDy: Float,
    val contactAlpha: Float,
    val contactBlur: Float,
    val contactDy: Float,
)

private fun shadowSpec(tier: ShadowTier, dark: Boolean): ShadowSpec = when (tier) {
    ShadowTier.Card -> if (dark) {
        ShadowSpec(0.34f, 32f, 8f, 0.16f, 14f, 2f)
    } else {
        ShadowSpec(0.075f, 32f, 8f, 0.028f, 14f, 2f)
    }
    ShadowTier.Raised -> if (dark) {
        ShadowSpec(0.38f, 36f, 10f, 0.18f, 16f, 2f)
    } else {
        ShadowSpec(0.085f, 36f, 10f, 0.032f, 16f, 2f)
    }
    ShadowTier.Dialog -> if (dark) {
        ShadowSpec(0.46f, 44f, 14f, 0.22f, 16f, 3f)
    } else {
        ShadowSpec(0.12f, 44f, 14f, 0.04f, 16f, 3f)
    }
}

private val ShadowLightInk = Color(0xFF0B1526)

private fun ShadowTier.fallbackElevation(): Dp = when (this) {
    ShadowTier.Card -> 4.dp
    ShadowTier.Raised -> 5.dp
    ShadowTier.Dialog -> 8.dp
}

/** Attach BEFORE the surface's own background/clip modifiers. */
@Composable
private fun Modifier.premiumShadow(
    corner: Dp,
    tier: ShadowTier,
    circle: Boolean = false,
): Modifier {
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
        val shape = if (circle) CircleShape else RoundedCornerShape(corner)
        return this.shadow(tier.fallbackElevation(), shape, clip = false)
    }
    return this.drawBehind {
        val spec = shadowSpec(tier, dark)
        val color = if (dark) Color.Black else ShadowLightInk
        val r = if (circle) size.minDimension / 2f else corner.toPx()
        val outline = Path().apply {
            if (circle) {
                addOval(Rect(0f, 0f, size.width, size.height))
            } else {
                addRoundRect(
                    RoundRect(
                        0f, 0f, size.width, size.height,
                        CornerRadius(r, r),
                    ),
                )
            }
        }.asAndroidPath()
        drawIntoCanvas { canvas ->
            val native = canvas.nativeCanvas
            val ambient = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                this.color = color.copy(alpha = spec.ambientAlpha).toArgb()
                maskFilter = BlurMaskFilter(
                    spec.ambientBlur.dp.toPx(),
                    BlurMaskFilter.Blur.NORMAL,
                )
            }
            native.save()
            native.translate(0f, spec.ambientDy.dp.toPx())
            native.drawPath(outline, ambient)
            native.restore()
            val contact = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                this.color = color.copy(alpha = spec.contactAlpha).toArgb()
                maskFilter = BlurMaskFilter(
                    spec.contactBlur.dp.toPx(),
                    BlurMaskFilter.Blur.NORMAL,
                )
            }
            native.save()
            native.translate(0f, spec.contactDy.dp.toPx())
            native.drawPath(outline, contact)
            native.restore()
        }
    }
}

/** Bare icon with a fixed footprint for row alignment — no ring,
 *  no filled disc (owner rule: icons never wear a border). One
 *  vocabulary everywhere (categories, devices, file rows). */
@Composable
private fun IconTile(kind: String, size: Int = 26, tile: Int = 54) {
    Box(
        modifier = Modifier.size(tile.dp),
        contentAlignment = Alignment.Center,
    ) {
        EtIcon(kind, size = size)
    }
}

/** Bare icon button (48dp touch target, ink icon) — no resting
 *  circle; the circle appears only as a soft press highlight.
 *  One vocabulary for Back and the Home gear. */
@Composable
private fun CircleChip(
    onClick: () -> Unit,
    description: String,
    content: @Composable () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(48.dp)
            .background(
                if (pressed) {
                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.10f)
                } else {
                    Color.Transparent
                },
                CircleShape,
            )
            .clip(CircleShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClickLabel = description,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) { content() }
}

/** Shared back button: a frosted glass disc (hairline border,
 *  gradient sheen) with the chevron, used top-left on every
 *  screen that goes back. 48dp touch target, press scale. */
@Composable
private fun BackChip(onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (pressed) 0.92f else 1f,
        animationSpec = spring(dampingRatio = 0.55f, stiffness = 600f),
        label = "backPress",
    )
    Box(
        modifier = Modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClickLabel = "Back",
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            shape = CircleShape,
            color = glassTint(),
            contentColor = MaterialTheme.colorScheme.onSurface,
            border = glassBorder(),
            modifier = Modifier
                .size(44.dp)
                .graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                },
        ) {
            Box(contentAlignment = Alignment.Center) {
                SurfaceGradientOverlay(22.dp, Modifier.fillMaxSize())
                EtIcon("chevron", size = 24)
            }
        }
    }
}

/**
 * App mark: a red file sheet in flight between a laptop (left)
 * and a phone (right), one motion dot trailing behind it — reads
 * as "file transfer" at a glance. Ink follows the theme; on Home
 * entry the file glides in from the laptop once (static under
 * reduced motion). Same motif as the launcher icon
 * (res/drawable/ic_launcher_foreground.xml), drawn on a 108-unit
 * grid so the two stay in sync.
 */
@Composable
private fun EtLogo(sizeDp: Int = 36) {
    val context = LocalContext.current
    val ink = MaterialTheme.colorScheme.onSurface
    val bg = MaterialTheme.colorScheme.background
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
    val glide = remember { Animatable(if (reduceMotion) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            glide.animateTo(1f, tween(800, easing = FastOutSlowInEasing))
        }
    }
    Canvas(Modifier.size(sizeDp.dp)) {
        val u = size.minDimension / 108f
        val strokeW = 2.6f * u
        // Laptop (left): screen + slim trapezoid base.
        drawRoundRect(
            color = ink,
            topLeft = Offset(25.2f * u, 42.5f * u),
            size = androidx.compose.ui.geometry.Size(17.3f * u, 18.7f * u),
            cornerRadius = androidx.compose.ui.geometry.CornerRadius(2.2f * u, 2.2f * u),
            style = Stroke(width = strokeW),
        )
        val base = Path().apply {
            moveTo(23f * u, 63.4f * u)
            lineTo(44.6f * u, 63.4f * u)
            lineTo(42.1f * u, 67f * u)
            lineTo(25.5f * u, 67f * u)
            close()
        }
        drawPath(base, color = ink, style = Stroke(width = strokeW))
        // Phone (right): rounded slab + camera pill.
        drawRoundRect(
            color = ink,
            topLeft = Offset(67f * u, 38.2f * u),
            size = androidx.compose.ui.geometry.Size(15.8f * u, 27.3f * u),
            cornerRadius = androidx.compose.ui.geometry.CornerRadius(3.6f * u, 3.6f * u),
            style = Stroke(width = strokeW),
        )
        drawRoundRect(
            color = ink,
            topLeft = Offset(72f * u, 41.8f * u),
            size = androidx.compose.ui.geometry.Size(5.8f * u, 2f * u),
            cornerRadius = androidx.compose.ui.geometry.CornerRadius(1f * u, 1f * u),
        )
        val t = glide.value
        // Motion dot trailing the file (fades as the file settles).
        drawCircle(
            color = ink.copy(alpha = 0.55f - 0.30f * t),
            radius = 1.4f * u,
            center = Offset(45.7f * u, 53.3f * u),
        )
        // The file: red sheet with a dog-ear fold, gliding in from
        // the laptop (x offset -4u -> 0) as it travels.
        val fx = (-4f + 4f * t) * u
        val sheet = Path().apply {
            moveTo(48.2f * u + fx, 44.3f * u)
            quadraticTo(
                48.2f * u + fx, 42.5f * u,
                50f * u + fx, 42.5f * u,
            )
            lineTo(56.9f * u + fx, 42.5f * u)
            lineTo(61.2f * u + fx, 46.8f * u)
            lineTo(61.2f * u + fx, 59.4f * u)
            quadraticTo(
                61.2f * u + fx, 61.2f * u,
                59.4f * u + fx, 61.2f * u,
            )
            lineTo(50f * u + fx, 61.2f * u)
            quadraticTo(
                48.2f * u + fx, 61.2f * u,
                48.2f * u + fx, 59.4f * u,
            )
            close()
        }
        drawPath(sheet, color = NOTHING_RED)
        // Fold crease lines in the background colour.
        drawLine(
            bg,
            Offset(56.9f * u + fx, 42.5f * u),
            Offset(56.9f * u + fx, 46.8f * u),
            strokeWidth = 1.2f * u,
        )
        drawLine(
            bg,
            Offset(56.9f * u + fx, 46.8f * u),
            Offset(61.2f * u + fx, 46.8f * u),
            strokeWidth = 1.2f * u,
        )
    }
}

/**
 * Shared borderless glass dialog shell (exit / clear-history /
 * receive prompt): frosted card, 24dp radius, gradient sheen,
 * soft shadow — deliberately NO hairline border. Own scrim
 * (window dim forced to 0) so Light/Dark read the same. Caller
 * lays out title (headlineSmall) / 8dp / body / 24dp / actions.
 */
@Composable
private fun GlassDialog(
    reduceMotion: Boolean,
    onDismiss: () -> Unit,
    content: @Composable () -> Unit,
) {
    val enter = remember { Animatable(if (reduceMotion) 1f else 0.92f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            enter.animateTo(1f, tween(240, easing = FastOutSlowInEasing))
        }
    }
    val fade = ((enter.value - 0.92f) / 0.08f).coerceIn(0f, 1f)
    val view = LocalView.current
    val darkScheme = MaterialTheme.colorScheme.background.luminance() < 0.5f
    SideEffect {
        var dialogWindow: android.view.Window? = null
        var node: android.view.View? = view
        while (node != null && dialogWindow == null) {
            dialogWindow = (node as? DialogWindowProvider)?.window
            node = node.parent as? android.view.View
        }
        val window = dialogWindow ?: return@SideEffect
        val params = window.attributes
        params.width = WindowManager.LayoutParams.MATCH_PARENT
        params.height = WindowManager.LayoutParams.MATCH_PARENT
        params.dimAmount = 0f
        window.attributes = params
        window.setBackgroundDrawable(ColorDrawable(android.graphics.Color.TRANSPARENT))
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            dismissOnBackPress = true,
            dismissOnClickOutside = true,
            usePlatformDefaultWidth = false,
        ),
    ) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(
                        Color.Black.copy(alpha = if (darkScheme) 0.55f else 0.38f),
                    )
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                    ) { onDismiss() },
            )
            Surface(
                modifier = Modifier
                    .padding(horizontal = SpaceScreen)
                    .fillMaxWidth()
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                    ) {}
                    .graphicsLayer {
                        scaleX = enter.value
                        scaleY = enter.value
                        alpha = fade
                    }
                    .premiumShadow(24.dp, ShadowTier.Dialog),
                shape = RoundedCornerShape(24.dp),
                color = glassTint(),
                contentColor = MaterialTheme.colorScheme.onSurface,
            ) {
                Box {
                    SurfaceGradientOverlay(24.dp, Modifier.matchParentSize())
                    Column(Modifier.padding(SpaceScreen)) { content() }
                }
            }
        }
    }
}

/**
 * Home Back confirmation: Cancel (default, keeps the app open) or
 * Exit (finishes the activity). Back gesture / outside tap
 * dismisses like Cancel.
 */
@Composable
private fun ExitConfirmDialog(
    transferActive: Boolean,
    reduceMotion: Boolean,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val enter = remember { Animatable(if (reduceMotion) 1f else 0.92f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            enter.animateTo(1f, tween(240, easing = FastOutSlowInEasing))
        }
    }
    val fade = ((enter.value - 0.92f) / 0.08f).coerceIn(0f, 1f)
    val view = LocalView.current
    val blurSupported = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    val darkScheme = MaterialTheme.colorScheme.background.luminance() < 0.5f
    // Full-screen transparent dialog window over the blurred
    // screen (see the content blur in EasyTransferScreen): a
    // light platform dim deepens the frost on API 31+; older
    // versions get the scheme-aware scrim drawn in composition.
    SideEffect {
        var dialogWindow: android.view.Window? = null
        var node: android.view.View? = view
        while (node != null && dialogWindow == null) {
            dialogWindow = (node as? DialogWindowProvider)?.window
            node = node.parent as? android.view.View
        }
        val window = dialogWindow ?: return@SideEffect
        val params = window.attributes
        params.width = WindowManager.LayoutParams.MATCH_PARENT
        params.height = WindowManager.LayoutParams.MATCH_PARENT
        params.dimAmount = if (blurSupported) 0.20f else 0f
        window.attributes = params
        window.setBackgroundDrawable(ColorDrawable(android.graphics.Color.TRANSPARENT))
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            dismissOnBackPress = true,
            dismissOnClickOutside = true,
            usePlatformDefaultWidth = false,
        ),
    ) {
        Box(Modifier.fillMaxSize()) {
            // Tap-catcher over the whole window (dismiss like an
            // outside tap); on pre-blur APIs it also carries the
            // dim so the backdrop still reads as a scrim.
            Box(
                Modifier
                    .fillMaxSize()
                    .background(
                        if (blurSupported) {
                            Color.Transparent
                        } else {
                            Color.Black.copy(alpha = if (darkScheme) 0.55f else 0.38f)
                        },
                    )
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                    ) { onDismiss() },
            )
            Surface(
                modifier = Modifier
                    .align(Alignment.Center)
                    .padding(horizontal = 24.dp)
                    .fillMaxWidth()
                    // Card taps stay on the card (the backdrop
                    // catcher behind would otherwise dismiss).
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                    ) {}
                    .graphicsLayer {
                        scaleX = enter.value
                        scaleY = enter.value
                        alpha = fade
                    }
                    .premiumShadow(24.dp, ShadowTier.Dialog),
                shape = RoundedCornerShape(24.dp),
                color = glassTint(),
                contentColor = MaterialTheme.colorScheme.onSurface,
            ) {
                Box {
                    SurfaceGradientOverlay(24.dp, Modifier.matchParentSize())
                    Column(Modifier.padding(24.dp)) {
                        Text(
                            "Close EasyTransfer?",
                            style = MaterialTheme.typography.headlineSmall,
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Text(
                            if (transferActive) {
                                "Files keep moving while EasyTransfer is closed."
                            } else {
                                "You can open it again anytime."
                            },
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(SpaceSection))
                        Row(horizontalArrangement = Arrangement.spacedBy(SpaceItem)) {
                            Button(
                                onClick = onDismiss,
                                modifier = Modifier.weight(1f).height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = MaterialTheme.colorScheme.surfaceVariant,
                                    contentColor = MaterialTheme.colorScheme.onSurface,
                                ),
                            ) { Text("Cancel") }
                            Button(
                                onClick = onConfirm,
                                modifier = Modifier.weight(1f).height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                            ) { Text("Exit") }
                        }
                    }
                }
            }
        }
    }
}

/** Phone/laptop/TV outline shapes for the device-to-device art. */
@Composable
private fun DeviceShape(kind: String) {
    val ink = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.85f)
    when (kind) {
        "phone" -> Canvas(Modifier.size(width = 44.dp, height = 88.dp)) {
            val strokeW = 1.6.dp.toPx()
            val inset = 2.dp.toPx()
            drawRoundRect(
                color = ink,
                topLeft = Offset(inset, inset),
                size = androidx.compose.ui.geometry.Size(
                    size.width - inset * 2,
                    size.height - inset * 2,
                ),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(
                    9.dp.toPx(),
                    9.dp.toPx(),
                ),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokeW),
            )
            // Camera pill near the top edge.
            drawRoundRect(
                color = ink,
                topLeft = Offset(center.x - 6.dp.toPx(), inset + 5.dp.toPx()),
                size = androidx.compose.ui.geometry.Size(12.dp.toPx(), 3.5.dp.toPx()),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(
                    1.75.dp.toPx(),
                    1.75.dp.toPx(),
                ),
            )
        }
        "laptop" -> Canvas(Modifier.size(width = 116.dp, height = 88.dp)) {
            val strokeW = 1.6.dp.toPx()
            val screenW = 102.dp.toPx()
            val screenH = 64.dp.toPx()
            val left = (size.width - screenW) / 2f
            drawRoundRect(
                color = ink,
                topLeft = Offset(left, 2.dp.toPx()),
                size = androidx.compose.ui.geometry.Size(screenW, screenH),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(
                    4.dp.toPx(),
                    4.dp.toPx(),
                ),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokeW),
            )
            // Base: slim trapezoid under the screen.
            val baseTop = 2.dp.toPx() + screenH + 3.dp.toPx()
            val baseInset = 6.dp.toPx()
            val baseDepth = 9.dp.toPx()
            val baseShrink = 3.dp.toPx()
            val path = androidx.compose.ui.graphics.Path().apply {
                moveTo(left - baseInset, baseTop)
                lineTo(left + screenW + baseInset, baseTop)
                lineTo(left + screenW - baseShrink, baseTop + baseDepth)
                lineTo(left + baseShrink, baseTop + baseDepth)
                close()
            }
            drawPath(
                path,
                color = ink,
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokeW),
            )
        }
        "tv" -> Canvas(Modifier.size(width = 116.dp, height = 88.dp)) {
            val strokeW = 1.6.dp.toPx()
            val w = 104.dp.toPx()
            val h = 58.dp.toPx()
            val left = (size.width - w) / 2f
            drawRoundRect(
                color = ink,
                topLeft = Offset(left, 2.dp.toPx()),
                size = androidx.compose.ui.geometry.Size(w, h),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(
                    4.dp.toPx(),
                    4.dp.toPx(),
                ),
                style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokeW),
            )
            drawLine(
                ink,
                Offset(center.x, 2.dp.toPx() + h),
                Offset(center.x, 2.dp.toPx() + h + 12.dp.toPx()),
                strokeWidth = strokeW,
            )
            drawLine(
                ink,
                Offset(center.x - 22.dp.toPx(), 2.dp.toPx() + h + 12.dp.toPx()),
                Offset(center.x + 22.dp.toPx(), 2.dp.toPx() + h + 12.dp.toPx()),
                strokeWidth = strokeW,
                cap = StrokeCap.Round,
            )
        }
        else -> IconTile(kind, size = 30, tile = 60)
    }
}

/** Rendered footprint of each DeviceShape, so the link can run edge
 *  to edge from the laptop outline (116dp) to the phone (44dp). */
private fun deviceShapeWidthDp(kind: String): Int = when (kind) {
    "phone" -> 44
    "laptop", "tv" -> 116
    else -> 60
}

/**
 * The animated connector between the two devices: an evenly pitched
 * dotted track running edge to edge with a Wi-Fi beacon at its centre.
 * The beacon's three arcs broadcast in sequence (inner -> outer) — a
 * gentle slow pulse while idle and a stronger, faster one during a
 * transfer, when dot waves also travel left -> right along the track.
 * Static under reduced motion.
 */
@Composable
private fun DeviceLink(active: Boolean, modifier: Modifier = Modifier) {
    val context = LocalContext.current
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
    val ink = MaterialTheme.colorScheme.onSurface
    val transition = rememberInfiniteTransition(label = "deviceLink")
    val wave by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            tween(if (active) 1100 else 2600, easing = LinearEasing),
            RepeatMode.Restart,
        ),
        label = "linkWave",
    )
    Canvas(modifier) {
        val cy = size.height / 2f
        val midX = size.width / 2f
        val gap = 11.dp.toPx()
        val count = maxOf(3, ((size.width - gap) / gap).toInt() + 1)
        val span = (count - 1) * gap
        val startX = (size.width - span) / 2f
        val clear = 22.dp.toPx()
        // Evenly pitched dots across the whole connector (the beacon
        // centre is left clear so the arcs read cleanly).
        for (i in 0 until count) {
            val x = startX + i * gap
            if (kotlin.math.abs(x - midX) < clear) continue
            val frac = if (count > 1) i / (count - 1f) else 0.5f
            var alpha = 0.30f
            var radius = 1.8.dp.toPx()
            if (active && !reduceMotion) {
                // Two soft glows sweeping sender -> receiver.
                var w = 0f
                for (k in 0..1) {
                    val ph = (wave + k * 0.5f) % 1f
                    val d = ((ph - frac) % 1f + 1f) % 1f
                    w = maxOf(w, (1f - minOf(d, 1f - d) * 3.0f).coerceIn(0f, 1f))
                }
                alpha += w * 0.72f
                radius *= 1f + w * 0.60f
            }
            drawCircle(
                color = ink.copy(alpha = alpha),
                radius = radius,
                center = Offset(x, cy),
            )
        }
        // Wi-Fi beacon: soft glow when active, arcs pulsing inner ->
        // outer, and the base dot.
        val bx = midX
        val baseY = cy + 9.dp.toPx()
        val strength = if (active) 1f else 0.62f
        if (active) {
            val glow = if (reduceMotion) {
                0.5f
            } else {
                0.5f + 0.5f * sin((wave * 2 * PI).toFloat())
            }
            drawCircle(
                brush = Brush.radialGradient(
                    listOf(ink.copy(alpha = 0.10f * glow), Color.Transparent),
                    center = Offset(bx, cy),
                    radius = 20.dp.toPx(),
                ),
                radius = 20.dp.toPx(),
                center = Offset(bx, cy),
            )
        }
        val radii = listOf(8f, 13.5f, 19f)
        for ((i, rDp) in radii.withIndex()) {
            val r = rDp.dp.toPx()
            val pulse = if (reduceMotion) {
                0.55f
            } else {
                val t = ((wave + i * 0.20f) % 1f + 1f) % 1f
                0.5f - 0.5f * cos((t * 2 * PI).toFloat())
            }
            val alpha = 0.26f + (0.36f + 0.38f * strength) * pulse * strength
            drawArc(
                color = ink.copy(alpha = alpha.coerceIn(0f, 1f)),
                startAngle = 225f,
                sweepAngle = 90f,
                useCenter = false,
                topLeft = Offset(bx - r, baseY - r),
                size = androidx.compose.ui.geometry.Size(r * 2, r * 2),
                style = Stroke(
                    width = (2.2f + 0.5f * pulse).dp.toPx(),
                    cap = StrokeCap.Round,
                ),
            )
        }
        val dotAlpha = if (reduceMotion) {
            0.72f
        } else {
            0.55f + 0.45f * (0.5f - 0.5f * cos(((wave + 0.55f) % 1f * 2 * PI).toFloat()))
        }
        drawCircle(
            color = ink.copy(alpha = dotAlpha),
            radius = 2.4.dp.toPx(),
            center = Offset(bx, baseY),
        )
    }
}

/**
 * Device-to-device line art: proper phone/laptop outlines, the
 * animated dotted Wi-Fi link running edge to edge between them, and
 * the real device names centred under each shape.
 */
@Composable
private fun DeviceArt(
    left: String,
    right: String,
    leftLabel: String,
    rightLabel: String,
    active: Boolean = false,
) {
    val leftW = deviceShapeWidthDp(left).dp
    val rightW = deviceShapeWidthDp(right).dp
    val labelStyle = MaterialTheme.typography.bodySmall.copy(
        fontSize = 11.sp,
        lineHeight = 14.sp,
    )
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.width(leftW), contentAlignment = Alignment.Center) {
                DeviceShape(left)
            }
            DeviceLink(
                active = active,
                modifier = Modifier
                    .weight(1f)
                    .padding(horizontal = 2.dp)
                    .height(88.dp),
            )
            Box(Modifier.width(rightW), contentAlignment = Alignment.Center) {
                DeviceShape(right)
            }
        }
        Spacer(Modifier.height(6.dp))
        Row(Modifier.fillMaxWidth()) {
            Text(
                leftLabel,
                style = labelStyle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Start,
                modifier = Modifier.weight(1f),
            )
            Text(
                rightLabel,
                style = labelStyle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.End,
                modifier = Modifier.weight(1f),
            )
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

private val NOTHING_RED = Color(0xFFD71921)

/**
 * Faint static dot grid behind all screens (Nothing OS lock-screen
 * texture). Drawn once per frame size, no animation state — the
 * scrolling content and translucent tiles float over it like the
 * Behance concept's glass panels over its dot field.
 */
@Composable
private fun DotGridBackdrop(modifier: Modifier = Modifier) {
    val ink = MaterialTheme.colorScheme.onSurface
    Canvas(modifier) {
        val spacing = 32.dp.toPx()
        val radius = 1.4.dp.toPx()
        var x = spacing / 2
        while (x < size.width) {
            var y = spacing / 2
            while (y < size.height) {
                drawCircle(color = ink.copy(alpha = 0.045f), radius = radius, center = Offset(x, y))
                y += spacing
            }
            x += spacing
        }
    }
}

/**
 * Soft ambient bloom behind everything: large, heavily blurred
 * colour fields (Nothing red as light, never as a fill) drifting
 * almost imperceptibly. Translucent glass panels float over it,
 * so the blur reads through them and the flat wireframe look
 * gains depth. Static under reduced motion.
 */
@Composable
@OptIn(ExperimentalComposeUiApi::class)
private fun AmbientBloom(reduceMotion: Boolean) {
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val transition = rememberInfiniteTransition(label = "bloom")
    val drift by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            tween(16000, easing = LinearEasing),
            RepeatMode.Reverse,
        ),
        label = "bloomDrift",
    )
    val dx = if (reduceMotion) 0f else (drift - 0.5f) * 28f
    fun orbColor(c: Color) = Brush.radialGradient(
        listOf(c, c.copy(alpha = 0f)),
    )
    Box(Modifier.fillMaxSize()) {
        // Red bloom, top-right (light, never a fill).
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .offset(x = (36f + dx).dp, y = (-110).dp)
                .size(420.dp)
                .blur(64.dp)
                .background(
                    orbColor(
                        NOTHING_RED.copy(alpha = if (dark) 0.16f else 0.10f),
                    ),
                    CircleShape,
                ),
        )
        // Warm/cool mist, bottom-left.
        Box(
            Modifier
                .align(Alignment.BottomStart)
                .offset(x = (-110).dp, y = (70f - dx).dp)
                .size(440.dp)
                .blur(72.dp)
                .background(
                    orbColor(
                        if (dark) {
                            Color(0xFF9DB4FF).copy(alpha = 0.07f)
                        } else {
                            Color(0xFFFFD9A8).copy(alpha = 0.22f)
                        },
                    ),
                    CircleShape,
                ),
        )
        // Faint neutral mist through the middle (behind the ring).
        Box(
            Modifier
                .align(Alignment.Center)
                .offset(x = (-dx * 0.6f).dp, y = 60.dp)
                .size(340.dp)
                .blur(64.dp)
                .background(
                    orbColor(
                        MaterialTheme.colorScheme.onSurface.copy(
                            alpha = if (dark) 0.06f else 0.05f,
                        ),
                    ),
                    CircleShape,
                ),
        )
    }
}

/** Frosted-glass tint: near-opaque surface over the bloom, so
 *  panels read as solid glass (the dot grid stops at the edge)
 *  while still taking a hint of the colour field behind them. */
@Composable
private fun glassTint(): Color {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.background.luminance() < 0.5f
    return scheme.surface.copy(alpha = if (dark) 0.82f else 0.96f)
}

/** Hairline glass border (stronger when [selected]). */
@Composable
private fun glassBorder(selected: Boolean = false): BorderStroke {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.background.luminance() < 0.5f
    return BorderStroke(
        if (selected) 1.5.dp else 1.dp,
        if (selected) {
            scheme.onSurface.copy(alpha = 0.85f)
        } else {
            scheme.onSurface.copy(alpha = if (dark) 0.22f else 0.16f)
        },
    )
}

/**
 * Cylindrical glass gradient laid over a surface's solid tint:
 * light catches the top edge, the fill settles darker toward the
 * base. Drawn as the first child inside the surface's shape so
 * the border and shadow stay crisp. Transparent enough that the
 * press ripple still reads through it.
 */
@Composable
private fun SurfaceGradientOverlay(radius: Dp, modifier: Modifier = Modifier.fillMaxSize()) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.background.luminance() < 0.5f
    Box(
        modifier
            .background(
                Brush.verticalGradient(
                    listOf(
                        scheme.onSurface.copy(alpha = if (dark) 0.10f else 0.05f),
                        Color.Transparent,
                        scheme.onSurface.copy(alpha = if (dark) 0.05f else 0.015f),
                        Color.Black.copy(alpha = if (dark) 0.10f else 0.03f),
                    ),
                ),
                RoundedCornerShape(radius),
            ),
    )
}

/** Type-aware bare glyph for a file name (photo/video/file). */
private fun fileIconForName(name: String): String {
    val ext = name.substringAfterLast('.', "").lowercase(Locale.US)
    return when (ext) {
        "jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "svg", "avif" -> "image"
        "mp4", "mov", "mkv", "webm", "avi", "3gp", "m4v" -> "video"
        else -> "file"
    }
}

/**
 * Frosted panel used for the device art and the destination
 * badge: glass tint + hairline border + a faint top-edge sheen
 * line, like light catching glass.
 */
@Composable
private fun FrostedPanel(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = glassTint(),
        border = glassBorder(),
        modifier = modifier.premiumShadow(28.dp, ShadowTier.Card),
    ) {
        Box {
            SurfaceGradientOverlay(28.dp, Modifier.matchParentSize())
            content()
            Box(
                Modifier
                    .align(Alignment.TopCenter)
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp)
                    .height(1.dp)
                    .background(
                        Brush.horizontalGradient(
                            listOf(
                                Color.Transparent,
                                MaterialTheme.colorScheme.onSurface.copy(alpha = 0.28f),
                                Color.Transparent,
                            ),
                        ),
                    ),
            )
        }
    }
}

/**
 * Where files land, shown properly: folder tile, micro-label,
 * folder name in semibold, and the full real path wrapping
 * underneath (never truncated). Used on Waiting ("Files go to")
 * and on the receive Done screen ("Saved to").
 */
@Composable
private fun DestinationBadge(label: String, path: String) {
    val folderName = path.trimEnd('/').substringAfterLast('/').ifBlank { path }
    FrostedPanel(Modifier.fillMaxWidth()) {
        Row(
            Modifier.padding(horizontal = CardPadH, vertical = CardPadV),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(48.dp)
                    .background(
                        MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.85f),
                        RoundedCornerShape(16.dp),
                    ),
                contentAlignment = Alignment.Center,
            ) {
                EtIcon("folder", size = 24)
            }
            Spacer(Modifier.size(IconGap))
            Column(Modifier.weight(1f)) {
                Text(
                    label.uppercase(),
                    style = MaterialTheme.typography.labelSmall.copy(
                        letterSpacing = 1.2.sp,
                        fontWeight = FontWeight.SemiBold,
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    folderName,
                    style = MaterialTheme.typography.titleMedium.copy(
                        fontWeight = FontWeight.SemiBold,
                    ),
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    path,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/**
 * Percussive staggered entrance for list/screen elements: each item
 * rises and fades in with an index-based delay (70ms per step).
 * Respects the system animator scale (reduced motion = instant).
 */
@Composable
private fun Modifier.StaggerIn(index: Int): Modifier {
    val context = LocalContext.current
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
    val progress = remember { Animatable(if (reduceMotion) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            delay(index * 70L)
            progress.animateTo(1f, tween(420, easing = FastOutSlowInEasing))
        }
    }
    return graphicsLayer {
        val p = progress.value
        alpha = p
        translationY = (1f - p) * 30f
        scaleX = 0.985f + 0.015f * p
        scaleY = 0.985f + 0.015f * p
    }
}

/**
 * SFTTV-style full-height home tile. Press: spring scale + a
 * one-shot ring of dots bursting from the centre + haptic tick.
 * Entry: staggered rise (see StaggerIn via staggerIndex).
 */
@Composable
private fun HomeTile(
    title: String,
    sub: String,
    icon: String,
    filled: Boolean,
    staggerIndex: Int,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (pressed) 0.97f else 1f,
        animationSpec = spring(dampingRatio = 0.55f, stiffness = 500f),
        label = "tilePress",
    )
    val ripple = remember { Animatable(0f) }
    LaunchedEffect(pressed) {
        if (pressed) {
            ripple.snapTo(0f)
            ripple.animateTo(1f, tween(650, easing = FastOutSlowInEasing))
        }
    }
    val ink = if (filled) {
        MaterialTheme.colorScheme.onPrimary
    } else {
        MaterialTheme.colorScheme.onSurface
    }
    val muted = if (filled) {
        MaterialTheme.colorScheme.onPrimary.copy(alpha = 0.65f)
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }
    Box(modifier = modifier.StaggerIn(staggerIndex)) {
        Surface(
            onClick = {
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                onClick()
            },
            interactionSource = interaction,
            shape = RoundedCornerShape(28.dp),
            color = if (filled) MaterialTheme.colorScheme.primary else glassTint(),
            contentColor = ink,
            border = if (filled) {
                null
            } else {
                glassBorder()
            },
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                }
                .premiumShadow(28.dp, ShadowTier.Raised),
        ) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                SurfaceGradientOverlay(28.dp)
                // Faint dotted ring in the tile's empty middle —
                // the one decorative motif, echoing the glyph rings.
                Canvas(Modifier.size(230.dp)) {
                    val center = Offset(size.width / 2, size.height / 2)
                    val ringR = size.minDimension / 2 - 10.dp.toPx()
                    val dots = 40
                    for (i in 0 until dots) {
                        val a = (2 * PI * i / dots - PI / 2).toFloat()
                        drawCircle(
                            color = ink.copy(alpha = 0.14f),
                            radius = 3.dp.toPx(),
                            center = Offset(
                                x = center.x + ringR * cos(a),
                                y = center.y + ringR * sin(a),
                            ),
                        )
                    }
                }
                if (ripple.value > 0f && ripple.value < 1f) {
                    Canvas(Modifier.size(280.dp)) {
                        val t = ripple.value
                        val maxR = size.minDimension / 2
                        for (i in 0 until 12) {
                            val a = (2 * PI * i / 12).toFloat()
                            val r = maxR * t
                            drawCircle(
                                color = ink.copy(alpha = (1f - t) * 0.5f),
                                radius = 4.dp.toPx(),
                                center = Offset(
                                    x = center.x + r * cos(a),
                                    y = center.y + r * sin(a),
                                ),
                            )
                        }
                    }
                }
                // Nothing-widget anatomy: bare icon on top (no ring
                // around icons anywhere), giant word bottom-left,
                // one muted sublabel.
                Column(
                    Modifier
                        .fillMaxSize()
                        .padding(24.dp),
                ) {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        EtIcon(icon, size = 34, tint = ink)
                    }
                    Spacer(Modifier.weight(1f))
                    Text(
                        title,
                        style = MaterialTheme.typography.headlineLarge.copy(
                            fontFamily = DotoFamily,
                            fontWeight = FontWeight.Bold,
                            fontSize = 44.sp,
                            lineHeight = 48.sp,
                        ),
                        color = ink,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        sub,
                        style = MaterialTheme.typography.bodyMedium,
                        color = muted,
                    )
                }
            }
        }
    }
}

/**
 * Segmented dot ring, Nothing Glyph-progress style.
 * Determinate: dots fill clockwise in discrete ticks; the leading
 * dot is red and pops (spring scale) each time the count ticks.
 * Indeterminate (waiting): a lit comet segment chases clockwise
 * over dim dots while faint rings ripple outward every few
 * seconds — calm, mostly still, no rigid spinning.
 */
@Composable
private fun GlyphRing(progress: Float?, sizeDp: Int = 230) {
    val transition = rememberInfiniteTransition(label = "glyphring")
    val chase by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(2400, easing = LinearEasing), RepeatMode.Restart),
        label = "chase",
    )
    val ripplePhase by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(3600, easing = LinearEasing), RepeatMode.Restart),
        label = "ripple",
    )
    val ink = MaterialTheme.colorScheme.onSurface
    val dim = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f)
    val dotCount = 48
    val filled = progress?.let { (it * dotCount).toInt().coerceIn(0, dotCount) }
    val leadPulse = remember { Animatable(1f) }
    var lastFilled by remember { mutableStateOf(-1) }
    LaunchedEffect(filled) {
        if (filled != null && lastFilled >= 0 && filled != lastFilled) {
            leadPulse.snapTo(1.8f)
            leadPulse.animateTo(1f, spring(dampingRatio = 0.35f, stiffness = 700f))
        }
        if (filled != null) lastFilled = filled
    }
    Canvas(Modifier.size(sizeDp.dp)) {
        val center = Offset(size.width / 2, size.height / 2)
        val ringRadius = minOf(size.width, size.height) / 2 - 14.dp.toPx()
        if (progress == null) {
            for (k in 0..1) {
                val t = (ripplePhase + k * 0.5f) % 1f
                drawCircle(
                    color = ink.copy(alpha = (1f - t) * 0.16f),
                    radius = ringRadius * (0.45f + 0.62f * t),
                    center = center,
                    style = Stroke(width = 2.dp.toPx()),
                )
            }
        }
        val head = chase * dotCount
        for (i in 0 until dotCount) {
            val angle = (2 * PI * i / dotCount - PI / 2).toFloat()
            val pos = Offset(
                x = center.x + ringRadius * cos(angle),
                y = center.y + ringRadius * sin(angle),
            )
            val isCurrent = filled != null && i == filled && filled < dotCount
            val isFilled = filled != null && i < filled
            val behind = ((head - i) % dotCount + dotCount) % dotCount
            val chaseAlpha = if (behind < 14f) 1f - behind / 14f else 0f
            drawCircle(
                color = when {
                    isCurrent -> NOTHING_RED
                    isFilled -> ink
                    progress == null && chaseAlpha > 0f -> ink.copy(alpha = 0.12f + chaseAlpha * 0.88f)
                    else -> dim
                },
                radius = if (isCurrent) 7.5.dp.toPx() * leadPulse.value else 5.5.dp.toPx(),
                center = pos,
            )
        }
        // Sparse hour ticks (12 / 4 / 8), like the reference timer.
        for (tick in listOf(-PI / 2, PI / 6, 5 * PI / 6)) {
            val a = tick.toFloat()
            val dir = Offset(cos(a), sin(a))
            drawLine(
                color = ink.copy(alpha = 0.55f),
                start = Offset(
                    center.x + dir.x * (ringRadius - 13.dp.toPx()),
                    center.y + dir.y * (ringRadius - 13.dp.toPx()),
                ),
                end = Offset(
                    center.x + dir.x * (ringRadius - 4.dp.toPx()),
                    center.y + dir.y * (ringRadius - 4.dp.toPx()),
                ),
                strokeWidth = 2.dp.toPx(),
                cap = StrokeCap.Round,
            )
        }
        // Centre recording dot.
        drawCircle(color = NOTHING_RED, radius = 5.dp.toPx(), center = center)
    }
}

/** Expanding pulse rings while searching for devices. */
@Composable
private fun SearchPulse(sizeDp: Int = 54) {
    val transition = rememberInfiniteTransition(label = "searchpulse")
    val phase by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(1800, easing = LinearEasing), RepeatMode.Restart),
        label = "pulse",
    )
    val ink = MaterialTheme.colorScheme.onSurface
    Canvas(Modifier.size(sizeDp.dp)) {
        val center = Offset(size.width / 2, size.height / 2)
        for (k in 0..1) {
            val t = (phase + k * 0.5f) % 1f
            drawCircle(
                color = ink.copy(alpha = (1f - t) * 0.5f),
                radius = size.minDimension / 2 * t,
                center = center,
                style = Stroke(width = 2.dp.toPx()),
            )
        }
        drawCircle(color = ink, radius = 4.dp.toPx(), center = center)
    }
}

/** Overshoot easing for dot pops: springs past 1 then settles. */
private fun easeOutBack(t: Float): Float {
    if (t <= 0f) return 0f
    if (t >= 1f) return 1f
    val c = 1.70158f
    val u = t - 1f
    return 1f + (c + 1f) * u * u * u + c * u * u
}

/**
 * Done mark built from dots: 21 dots sampled evenly by arc
 * length along the tick polyline (rounded, optically centred),
 * each popping in order with an overshoot spring; the tip dot
 * settles red. Driven by [progress] from DoneHero's timeline.
 */
@Composable
private fun DotMatrixCheck(
    progress: Float,
    sizeDp: Int = 124,
) {
    val ink = MaterialTheme.colorScheme.onSurface
    Canvas(Modifier.size(sizeDp.dp)) {
        val a = Offset(size.width * 0.15f, size.height * 0.53f)
        val b = Offset(size.width * 0.40f, size.height * 0.75f)
        val c = Offset(size.width * 0.87f, size.height * 0.23f)
        val len1 = sqrt((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y))
        val len2 = sqrt((c.x - b.x) * (c.x - b.x) + (c.y - b.y) * (c.y - b.y))
        val total = len1 + len2
        val count = 21
        val baseR = 4.6.dp.toPx() * (sizeDp / 124f)
        for (idx in 0 until count) {
            val local = (progress * count - idx).coerceIn(0f, 1f)
            if (local <= 0f) continue
            val d = total * idx / (count - 1).toFloat()
            val pos = if (d <= len1) {
                val t = if (len1 == 0f) 0f else d / len1
                Offset(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
            } else {
                val t = if (len2 == 0f) 0f else (d - len1) / len2
                Offset(b.x + (c.x - b.x) * t, b.y + (c.y - b.y) * t)
            }
            val eased = easeOutBack(local)
            val isTip = idx == count - 1
            val tipMix = if (isTip) ((local - 0.7f) / 0.3f).coerceIn(0f, 1f) else 0f
            drawCircle(
                color = lerp(ink, NOTHING_RED, tipMix).copy(alpha = local),
                radius = baseR * (0.3f + 0.7f * eased) * (1f + 0.18f * tipMix),
                center = pos,
            )
        }
    }
}

/**
 * Done hero — one choreographed ~1.75s celebration, then still:
 * ring seals clockwise with a red leading dot + fading trail
 * (0–700ms), dot-matrix check springs in (300–1050ms, haptic
 * tick as it closes), then a soft halo swell, two ripples and
 * 14 particles radiate from the ring edge (950–1750ms).
 * Instant/static under reduced motion.
 */
@Composable
private fun DoneHero(reduceMotion: Boolean, sizeDp: Int = 260) {
    val haptic = LocalHapticFeedback.current
    val ring = remember { Animatable(if (reduceMotion) 1f else 0f) }
    val check = remember { Animatable(if (reduceMotion) 1f else 0f) }
    val halo = remember { Animatable(if (reduceMotion) 1f else 0f) }
    val burst = remember { Animatable(if (reduceMotion) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            launch { ring.animateTo(1f, tween(700, easing = FastOutSlowInEasing)) }
            launch {
                delay(300)
                check.animateTo(1f, tween(750, easing = FastOutSlowInEasing))
            }
            launch {
                delay(950)
                halo.animateTo(1f, tween(800, easing = FastOutSlowInEasing))
            }
            launch {
                delay(1000)
                burst.animateTo(1f, tween(750, easing = FastOutSlowInEasing))
            }
            launch {
                delay(1050)
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
            }
        }
    }
    val ink = MaterialTheme.colorScheme.onSurface
    val dim = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f)
    val scaleFactor = sizeDp / 260f
    Box(Modifier.size(sizeDp.dp), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val center = Offset(size.width / 2, size.height / 2)
            val ringR = minOf(size.width, size.height) / 2 - 16.dp.toPx()
            // Halo swell + neutral glow behind the check.
            val ht = halo.value
            if (ht > 0f && ht < 1f) {
                val peak = sin(PI.toFloat() * ht)
                drawCircle(
                    brush = Brush.radialGradient(
                        colors = listOf(
                            NOTHING_RED.copy(alpha = 0.20f * peak),
                            Color.Transparent,
                        ),
                        center = center,
                        radius = ringR * (0.45f + 0.55f * ht),
                    ),
                    radius = ringR * (0.45f + 0.55f * ht),
                    center = center,
                )
                drawCircle(
                    brush = Brush.radialGradient(
                        colors = listOf(
                            ink.copy(alpha = 0.07f * peak),
                            Color.Transparent,
                        ),
                        center = center,
                        radius = ringR * (0.65f + 0.45f * ht),
                    ),
                    radius = ringR * (0.65f + 0.45f * ht),
                    center = center,
                )
            }
            // Ring: dots pop in clockwise, red lead + fading trail.
            val count = 48
            val filledF = ring.value * count
            val filled = filledF.toInt().coerceIn(0, count)
            for (i in 0 until count) {
                val a = (2 * PI * i / count - PI / 2).toFloat()
                val pos = Offset(
                    x = center.x + ringR * cos(a),
                    y = center.y + ringR * sin(a),
                )
                val isLead = i == filled && filled < count
                if (isLead) {
                    drawCircle(
                        color = NOTHING_RED.copy(alpha = 0.25f),
                        radius = (13f * scaleFactor).dp.toPx(),
                        center = pos,
                    )
                }
                val local = (filledF - i).coerceIn(0f, 1f)
                val eased = easeOutBack(local)
                val color = when {
                    isLead -> NOTHING_RED
                    filled < count && i == filled - 1 -> NOTHING_RED.copy(alpha = 0.55f)
                    filled < count && i == filled - 2 -> NOTHING_RED.copy(alpha = 0.28f)
                    i < filled -> ink
                    else -> dim
                }
                val radius = if (isLead) {
                    (7.5f * scaleFactor).dp.toPx()
                } else {
                    (5.2f * scaleFactor).dp.toPx() * (0.55f + 0.45f * eased)
                }
                drawCircle(color = color, radius = radius, center = pos)
            }
            // Completion: two ripples + particles from the ring edge.
            val bt = burst.value
            if (bt > 0f && bt < 1f) {
                val p2 = ((bt - 0.28f) / 0.72f).coerceIn(0f, 1f)
                listOf(bt to ink, p2 to NOTHING_RED).forEach { (p, col) ->
                    if (p > 0f) {
                        drawCircle(
                            color = col.copy(alpha = (1f - p) * 0.40f),
                            radius = ringR + (8f + 54f * p).dp.toPx(),
                            center = center,
                            style = Stroke(width = (2f - 1.2f * p).dp.toPx()),
                        )
                    }
                }
                val u = 1f - bt
                val dec = 1f - u * u * u
                for (i in 0 until 14) {
                    val a = (2 * PI * i / 14).toFloat() + 0.22f + 0.18f * bt
                    val r = (ringR - 4.dp.toPx()) + 38.dp.toPx() * dec
                    drawCircle(
                        color = (if (i % 4 == 0) NOTHING_RED else ink)
                            .copy(alpha = (1f - bt) * 0.85f),
                        radius = (3f * (1f - 0.35f * bt) * scaleFactor).dp.toPx(),
                        center = Offset(
                            x = center.x + r * cos(a),
                            y = center.y + r * sin(a),
                        ),
                    )
                }
            }
        }
        DotMatrixCheck(
            progress = check.value,
            sizeDp = (sizeDp * 0.60f).toInt(),
        )
    }
}

/** "Done" in Doto: per-letter spring pops (from ~650ms). */
@Composable
private fun DoneWord(reduceMotion: Boolean = false) {
    val progress = remember { Animatable(if (reduceMotion) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (!reduceMotion) {
            delay(650)
            progress.animateTo(1f, tween(520, easing = FastOutSlowInEasing))
        }
    }
    val letters = "Done"
    Row {
        letters.forEachIndexed { i, ch ->
            val start = i * 0.12f
            val local = ((progress.value - start) / 0.55f).coerceIn(0f, 1f)
            val eased = easeOutBack(local)
            Box(
                Modifier.graphicsLayer {
                    alpha = local
                    val s = 0.65f + 0.35f * eased
                    scaleX = s
                    scaleY = s
                    translationY = (1f - eased.coerceAtMost(1f)) * 20f
                },
            ) {
                Text(
                    ch.toString(),
                    style = MaterialTheme.typography.headlineMedium.copy(
                        fontFamily = DotoFamily,
                        fontWeight = FontWeight.Bold,
                        fontSize = 44.sp,
                        lineHeight = 48.sp,
                    ),
                )
            }
        }
    }
}

/**
 * One bento tile on the Pick-a-file board: bare glyph top-left,
 * Doto word bottom-left, frosted glass over the bloom. No ring
 * around the icon, no chevron — the tile itself is the button.
 */
@Composable
private fun PickCategoryTile(
    icon: String,
    label: String,
    wordSize: Int,
    heightDp: Int,
    staggerIndex: Int,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(28.dp),
        color = glassTint(),
        border = glassBorder(),
        modifier = modifier
            .then(if (heightDp > 0) Modifier.height(heightDp.dp) else Modifier.fillMaxHeight())
            .StaggerIn(staggerIndex)
            .premiumShadow(28.dp, ShadowTier.Card),
    ) {
        Box(Modifier.fillMaxSize()) {
            SurfaceGradientOverlay(28.dp)
            Column(
                Modifier
                    .fillMaxSize()
                    .padding(24.dp),
            ) {
                EtIcon(icon, size = 30)
                Spacer(Modifier.weight(1f))
                Text(
                    label.uppercase(),
                    style = MaterialTheme.typography.headlineSmall.copy(
                        fontFamily = DotoFamily,
                        fontWeight = FontWeight.Bold,
                        fontSize = wordSize.sp,
                        lineHeight = (wordSize + 4).sp,
                        letterSpacing = 0.4.sp,
                    ),
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

/** Square multi-pick marker (replaces the old circular tick):
 *  24dp square, 6dp radius — empty hairline with a frosted fill
 *  (darker scrim over photos), filled red with a white check
 *  when picked. 44dp touch target. */
@Composable
private fun PickSelectSquare(
    checked: Boolean,
    onPhoto: Boolean = false,
    onToggle: () -> Unit,
) {
    Box(
        Modifier
            .size(44.dp)
            .clickable { onToggle() },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(24.dp)
                .clip(RoundedCornerShape(6.dp))
                .background(
                    when {
                        checked -> NOTHING_RED
                        onPhoto -> Color.Black.copy(alpha = 0.38f)
                        else -> MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.45f)
                    },
                )
                .border(
                    1.2.dp,
                    when {
                        checked -> NOTHING_RED
                        onPhoto -> Color.White.copy(alpha = 0.85f)
                        else -> MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
                    },
                    RoundedCornerShape(6.dp),
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) {
                EtIcon("check", size = 14, tint = Color.White)
            }
        }
    }
}

/** One photo/video mosaic cell: full-bleed rounded thumb, tap =
 *  send now, long-press or the corner square = multi-pick. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PickThumb(
    entry: PickEntry,
    checked: Boolean,
    isVideo: Boolean,
    modifier: Modifier = Modifier,
    onTap: () -> Unit,
    onToggle: () -> Unit,
) {
    val context = LocalContext.current
    val uri = entry.uri
    val thumb by produceState<ImageBitmap?>(null, uri) {
        value = if (uri == null) {
            null
        } else {
            try {
                withContext(Dispatchers.IO) {
                    context.contentResolver.loadThumbnail(
                        uri,
                        Size(216, 216),
                        null,
                    )?.asImageBitmap()
                }
            } catch (t: Throwable) {
                null
            }
        }
    }
    Box(
        modifier = modifier
            .aspectRatio(1f)
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .combinedClickable(onClick = onTap, onLongClick = onToggle),
    ) {
        if (thumb != null) {
            Image(
                bitmap = thumb!!,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                EtIcon(
                    if (isVideo) "video" else "image",
                    size = 30,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (checked) {
            Box(
                Modifier
                    .fillMaxSize()
                    .border(3.dp, NOTHING_RED, RoundedCornerShape(14.dp)),
            )
        }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .padding(8.dp),
        ) {
            PickSelectSquare(checked, onPhoto = true, onToggle)
        }
    }
}

/** Pulsing skeleton placeholders while a category loads (grid
 *  cells for Photos/Videos, rows elsewhere). Static under
 *  reduced motion. */
@Composable
private fun PickSkeleton(grid: Boolean, reduceMotion: Boolean) {
    val transition = rememberInfiniteTransition(label = "pickSkeleton")
    val pulse by transition.animateFloat(
        initialValue = 0.35f,
        targetValue = 0.65f,
        animationSpec = infiniteRepeatable(
            tween(900, easing = LinearEasing),
            RepeatMode.Reverse,
        ),
        label = "pulse",
    )
    val tone = MaterialTheme.colorScheme.surfaceVariant.copy(
        alpha = if (reduceMotion) 0.5f else pulse,
    )
    if (grid) {
        repeat(3) { row ->
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.StaggerIn(row),
            ) {
                repeat(3) {
                    Box(
                        Modifier
                            .weight(1f)
                            .aspectRatio(1f)
                            .clip(RoundedCornerShape(14.dp))
                            .background(tone),
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    } else {
        repeat(5) { index ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(72.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(tone)
                    .StaggerIn(index),
            )
            Spacer(Modifier.height(SpaceItem))
        }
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
        shape = RoundedCornerShape(24.dp),
        // Frosted glass over the bloom: near-opaque tint, soft
        // elevation and a cylindrical gradient, hairline border.
        color = glassTint(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = glassBorder(selected),
        modifier = Modifier.fillMaxWidth().premiumShadow(24.dp, ShadowTier.Card),
    ) {
        Box {
            SurfaceGradientOverlay(24.dp)
            Row(
                modifier = Modifier.padding(horizontal = CardPadH, vertical = CardPadV),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconTile(kind, size = 26, tile = 48)
                Spacer(Modifier.size(IconGap))
                Column(Modifier.weight(1f)) {
                    Text(
                        name,
                        style = MaterialTheme.typography.titleMedium.copy(
                            fontWeight = FontWeight.SemiBold,
                            fontSize = 17.sp,
                        ),
                    )
                    Spacer(Modifier.height(2.dp))
                    // Short kinds ("Laptop"/"Phone") render as the Nothing
                    // micro-label: uppercase, tracked, muted. Longer
                    // helper sentences stay normal body text.
                    if (sub.length <= 12) {
                        Text(
                            sub.uppercase(),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        Text(sub, style = MaterialTheme.typography.bodyMedium)
                    }
                }
                Spacer(Modifier.size(8.dp))
                EtIcon(
                    "chevron-right",
                    size = 24,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/** Uppercase grey group label above a settings row group. */
@Composable
private fun SettingsGroupLabel(text: String) {
    Text(
        text.uppercase(),
        style = MaterialTheme.typography.labelSmall.copy(
            letterSpacing = 0.9.sp,
            fontWeight = FontWeight.SemiBold,
        ),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(bottom = 12.dp),
    )
}

/**
 * Nothing OS settings row: flat and hairline-separated — thin
 * outline icon in a circle chip, semibold label, grey sublabel,
 * trailing chevron. The whole row is the tap target.
 */
@Composable
private fun SettingsRow(
    icon: String,
    label: String,
    sub: String,
    onClick: () -> Unit,
) {
    Column {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(onClick = onClick)
                .padding(vertical = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconTile(icon, size = 24, tile = 48)
            Spacer(Modifier.size(IconGap))
            Column(Modifier.weight(1f)) {
                Text(
                    label,
                    style = MaterialTheme.typography.titleSmall.copy(
                        fontWeight = FontWeight.SemiBold,
                    ),
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    sub,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.size(8.dp))
            EtIcon(
                "chevron-right",
                size = 22,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        HorizontalDivider(
            color = MaterialTheme.colorScheme.outline.copy(alpha = 0.45f),
            modifier = Modifier.padding(start = 60.dp),
        )
    }
}

/**
 * One History journal row: frosted glass card like the Done chip —
 * file-type glyph, name (or "N files" + the names underneath),
 * direction · other device · size · time, trailing direction
 * glyph. Completed received rows are tappable (open the file);
 * everything else is display-only. Failures read "Didn’t finish"
 * in the error colour.
 */
@Composable
private fun HistoryRow(
    entry: HistoryEntry,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val single = entry.files.size == 1
    val title = when {
        single -> entry.files.first()
        entry.files.isEmpty() -> "Transfer"
        else -> "${entry.files.size} files"
    }
    val iconKind = if (single) fileIconForName(entry.files.first()) else "file"
    val dirText = if (entry.direction == "sent") {
        "Sent to ${entry.peer}"
    } else {
        "From ${entry.peer}"
    }
    val sub = buildString {
        append(dirText)
        if (entry.totalBytes > 0L) append(" · ${formatPickSize(entry.totalBytes)}")
        append(" · ${historyTimeLabel(entry.ts)}")
        if (!entry.ok) append(" · Didn’t finish")
    }
    val clickable = entry.direction == "received" && entry.ok
    Surface(
        shape = RoundedCornerShape(20.dp),
        color = glassTint(),
        border = glassBorder(),
        modifier = modifier
            .fillMaxWidth()
            .premiumShadow(20.dp, ShadowTier.Card)
            .clickable(enabled = clickable, onClick = onClick),
    ) {
        Box {
            SurfaceGradientOverlay(20.dp, Modifier.matchParentSize())
            Row(
                Modifier.padding(horizontal = CardPadH, vertical = CardPadV),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconTile(iconKind, size = 26, tile = 48)
                Spacer(Modifier.size(IconGap))
                Column(Modifier.weight(1f)) {
                    Text(
                        title,
                        style = MaterialTheme.typography.titleMedium.copy(
                            fontWeight = FontWeight.SemiBold,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(2.dp))
                    Text(
                        sub,
                        style = MaterialTheme.typography.bodySmall,
                        color = if (entry.ok) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            MaterialTheme.colorScheme.error
                        },
                    )
                    if (!single && entry.files.isNotEmpty()) {
                        Spacer(Modifier.height(2.dp))
                        Text(
                            entry.files.joinToString(" · "),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Spacer(Modifier.size(8.dp))
                EtIcon(
                    if (entry.direction == "sent") "send" else "receive",
                    size = 20,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/** Flow depth per destination — decides forward vs back motion. *//** Flow depth per destination — decides forward vs back motion. */
private fun navDepth(key: String): Int = when (key) {
    "home" -> 0
    "pick", "receive", "settings", "history" -> 1
    "device", "advanced" -> 2
    "sending", "otherways" -> 3
    "far" -> 4
    else -> 0
}

/**
 * Paired screen enter/exit: forward moves slide left, back moves
 * mirror them right, Settings rises like a sheet from the bottom
 * (and sinks away on return). Reduced motion = instant swap.
 * In-place content changes (sending->done) never reach here.
 */
private fun screenTransitionSpec(
    initial: String,
    target: String,
    reduceMotion: Boolean,
): ContentTransform {
    if (reduceMotion) {
        return EnterTransition.None togetherWith ExitTransition.None
    }
    val spec = tween<Float>(380, easing = FastOutSlowInEasing)
    fun slideSpec() = tween<androidx.compose.ui.unit.IntOffset>(
        380, easing = FastOutSlowInEasing,
    )
    return when {
        target == "settings" -> {
            (slideInVertically(slideSpec()) { it / 3 } + fadeIn(spec)) togetherWith
                (fadeOut(tween(240, easing = FastOutSlowInEasing)) +
                    scaleOut(tween<Float>(380, easing = FastOutSlowInEasing), 0.98f))
        }
        initial == "settings" -> {
            (slideInHorizontally(slideSpec()) { -it / 10 } + fadeIn(spec)) togetherWith
                (slideOutVertically(slideSpec()) { it / 3 } + fadeOut(spec))
        }
        navDepth(target) >= navDepth(initial) -> {
            (slideInHorizontally(slideSpec()) { (it * 0.10f).toInt() } + fadeIn(spec)) togetherWith
                (slideOutHorizontally(slideSpec()) { -(it * 0.10f).toInt() } +
                    fadeOut(spec) +
                    scaleOut(tween<Float>(380, easing = FastOutSlowInEasing), 0.985f))
        }
        else -> {
            (slideInHorizontally(slideSpec()) { -(it * 0.10f).toInt() } + fadeIn(spec)) togetherWith
                (slideOutHorizontally(slideSpec()) { (it * 0.10f).toInt() } +
                    fadeOut(spec) +
                    scaleOut(tween<Float>(380, easing = FastOutSlowInEasing), 0.985f))
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun EasyTransferScreen(themeMode: String, onThemeModeChange: (String) -> Unit) {
    val context = LocalContext.current
    remember(context) { TransferHistory.init(context) }
    val haptic = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val logLines = remember { mutableStateListOf<String>() }
    var peer by remember { mutableStateOf("") }
    var receiveFolder by remember { mutableStateOf(receiveFolderPath(context)) }
    var sending by remember { mutableStateOf(false) }
    var lastServiceStatus by remember { mutableStateOf("") }

    // Simple screens (default): home -> send / receive, one step at a
    // time. The full console stays under "Advanced tools".
    var screen by remember { mutableStateOf("home") }
    var advanced by remember { mutableStateOf(false) }
    var lanReceiving by remember { mutableStateOf(false) }
    var stopWaitingAfterReceive by remember { mutableStateOf(false) }

    val prefs = context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)

    // SFTTV-style flow: home -> pick -> device -> sending; receive is a
    // waiting screen. "far" opens only from Other ways; "settings" is
    // behind the gear on Home.
    var pickKind by remember { mutableStateOf<String?>(null) }
    var pickBucket by remember { mutableStateOf("") }
    val pickEntries = remember { mutableStateListOf<PickEntry>() }
    val pickChecked = remember { mutableStateListOf<Uri>() }
    var pickLoading by remember { mutableStateOf(false) }
    var permTick by remember { mutableStateOf(0) }
    var staging by remember { mutableStateOf(false) }
    var sendOutcome by remember { mutableStateOf<String?>(null) }
    var showExitConfirm by remember { mutableStateOf(false) }
    var showClearHistory by remember { mutableStateOf(false) }
    var transferActive by remember { mutableStateOf(false) }
    var recvDoneText by remember { mutableStateOf<String?>(null) }
    var farBack by remember { mutableStateOf("device") }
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
    val historyEntries by TransferHistory.entries.collectAsState()

    // Shared plain progress block for the simple screens: device-to-device
    // header, big % ring, one plain status line (sample-kit structure).
    val simpleProgress: @Composable () -> Unit = {
        if (transferProgress >= 0f) {
            val other = discovered.firstOrNull { it.address == peer }
            val otherName = other?.label?.substringBefore(" (")?.ifBlank { other.label }
                ?: "Other device"
            val otherIcon = deviceKind(other?.label ?: "")
            val isDarkScheme = MaterialTheme.colorScheme.background.luminance() < 0.5f
            val accent = if (isDarkScheme) Color(0xFFFB923C) else Color(0xFFEA580C)
            val doneColor = if (isDarkScheme) Color(0xFF34D399) else Color(0xFF16A34A)
            Spacer(Modifier.height(SpaceSection))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.weight(1f),
                ) {
                    EtIcon(if (lanReceiving) otherIcon else "phone", size = 38)
                    Text(
                        if (lanReceiving) otherName else TransferService.deviceAlias(context),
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
                        if (lanReceiving) TransferService.deviceAlias(context) else otherName,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
            Spacer(Modifier.height(SpaceItem))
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
            Spacer(Modifier.height(SpaceTitleToSub))
            Text(humanStatus(serviceStatus), style = MaterialTheme.typography.titleMedium)
            Text(
                "You can close this and come back.",
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }

    // Appearance picker (System / Light / Dark), same row in both apps.
    // Nothing-style segmented pill: sliding selected segment over a
    // quiet track — no more chunky Material buttons.
    val appearancePicker: @Composable () -> Unit = {
        val options = listOf("system" to "System", "light" to "Light", "dark" to "Dark")
        val selectedIndex =
            options.indexOfFirst { it.first == themeMode }.coerceAtLeast(0)
        val indicator by animateFloatAsState(
            targetValue = selectedIndex.toFloat(),
            animationSpec = tween(300, easing = FastOutSlowInEasing),
            label = "appearanceSlide",
        )
        BoxWithConstraints(
            Modifier
                .fillMaxWidth()
                .height(52.dp)
                .background(
                    MaterialTheme.colorScheme.surfaceVariant,
                    RoundedCornerShape(26.dp),
                )
                .border(
                    1.dp,
                    MaterialTheme.colorScheme.outline,
                    RoundedCornerShape(26.dp),
                ),
        ) {
            val segW = maxWidth / 3
            Box(
                Modifier
                    .fillMaxHeight()
                    .width(segW)
                    .offset { androidx.compose.ui.unit.IntOffset(
                        (segW.toPx() * indicator).roundToInt(), 0,
                    ) }
                    .background(
                        MaterialTheme.colorScheme.primary,
                        RoundedCornerShape(26.dp),
                    ),
            )
            Row(Modifier.fillMaxSize()) {
                options.forEach { (value, label) ->
                    val selected = themeMode == value
                    Box(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clickable { onThemeModeChange(value) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            label,
                            style = MaterialTheme.typography.titleSmall,
                            color = if (selected) {
                                MaterialTheme.colorScheme.onPrimary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    }
                }
            }
        }
    }
    // Load a picker list (MediaStore) whenever the category changes.
    LaunchedEffect(pickKind, pickBucket, permTick) {
        val kind = pickKind ?: return@LaunchedEffect
        pickLoading = true
        val entries = withContext(Dispatchers.IO) { pickEntriesFor(context, kind, pickBucket) }
        pickEntries.clear()
        pickEntries.addAll(entries)
        pickLoading = false
    }

    /** Cancel LAN waiting entirely (receiver stops, notification goes). */
    fun stopLanReceive() {
        context.stopService(Intent(context, TransferService::class.java))
        lanReceiving = false
    }

    /**
     * Leaving Receive: if nothing is arriving, cancel waiting right
     * away; if a file is mid-arrival, go Home now and stop waiting
     * automatically once that transfer settles (sticky-outcome
     * effect below), so Back never kills a file in flight.
     */
    fun leaveReceive() {
        if (transferProgress in 0f..1f) {
            stopWaitingAfterReceive = true
        } else {
            stopLanReceive()
        }
        screen = "home"
    }

    // Sticky send/receive outcomes for the Sending + Receive screens:
    // the service status line moves on quickly after finishing.
    LaunchedEffect(serviceStatus, transferProgress, screen) {
        val lower = serviceStatus.lowercase(Locale.US)
        if (screen == "sending" && sendOutcome == null) {
            when {
                lower.startsWith("send failed") -> {
                    sendOutcome = "failed"
                    transferActive = false
                }
                lower.startsWith("sent ") -> {
                    sendOutcome = "done"
                    transferActive = false
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                }
                transferProgress >= 1f && lower.contains("sending") -> {
                    sendOutcome = "done"
                    transferActive = false
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                }
            }
        }
        if (transferProgress in 0f..1f && transferProgress > 0f) recvDoneText = null
        if (recvDoneText == null &&
            (lower.contains("received transfer into") ||
                (lower.startsWith("received ") && lower.contains("-> saved")))
        ) {
            val m = Regex("^Received (.+?) ->").find(serviceStatus)
            recvDoneText = m?.groupValues?.get(1) ?: "Your files arrived."
            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        }
        // Backed out of Receive mid-transfer: waiting ends now that
        // this transfer settled, so no notification lingers.
        if (stopWaitingAfterReceive &&
            (recvDoneText != null || lower.contains("receive interrupted") ||
                lower.contains("receive failed"))
        ) {
            stopWaitingAfterReceive = false
            stopLanReceive()
        }
    }

    LaunchedEffect(serviceStatus) {
        if (serviceStatus.isNotEmpty() && serviceStatus != lastServiceStatus) {
            lastServiceStatus = serviceStatus
            // %-progress lines are shown on the progress bar, not spammed into the log.
            val isPercentLine = Regex("\\d+% \\(").containsMatchIn(serviceStatus)
            val lowerStatus = serviceStatus.lowercase(Locale.US)
            if (lowerStatus.startsWith("sent ") ||
                lowerStatus.startsWith("send failed") ||
                lowerStatus.startsWith("wan send failed") ||
                lowerStatus.startsWith("direct send failed") ||
                serviceStatus == "idle"
            ) {
                transferActive = false
            }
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
        // Nothing starts on open (SFTTV: tap Send or Receive first).
        // Auto-starting the receiver/discovery here left a permanent
        // foreground-service notification the user never asked for.
        // The Send tap starts discovery; the Receive screen starts
        // waiting (see the screen effect below).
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
                val peerLabel = (discovered + recentPeers)
                    .firstOrNull { it.address == peer.trim() }
                    ?.label?.substringBefore(" (")?.takeIf { it.isNotBlank() }
                    ?: peer.trim()
                startSendService(
                    context, file.absolutePath, peer.trim(), expectedFp(context),
                    peerLabel = peerLabel,
                )
                transferActive = true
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

    // --- SFTTV flow helpers (pick -> device -> sending) ---

    fun mediaPerms(): Array<String> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
        } else {
            arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        }

    fun hasMediaPerms(): Boolean = mediaPerms().all {
        ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED
    }

    val mediaPermLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            permTick++
        }

    fun ensureMediaPerms() {
        if (!hasMediaPerms()) mediaPermLauncher.launch(mediaPerms())
    }

    fun ensureDiscover() {
        val intent = Intent(context, TransferService::class.java).apply {
            action = TransferService.ACTION_DISCOVER
        }
        try {
            ContextCompat.startForegroundService(context, intent)
        } catch (t: Throwable) {
            log("discovery restart failed: ${t.message}")
        }
    }

    /** Copy picked content uris to cache staging, then (usually) go to
     *  the device screen. Multi-pick stages every checked file. */
    fun stageUris(uris: List<Uri>, goToDevice: Boolean = true) {
        if (staging || uris.isEmpty()) return
        scope.launch {
            staging = true
            try {
                for (uri in uris) {
                    val file = withContext(Dispatchers.IO) { copyPicked(context, uri) }
                    if (queuedFiles.none { it.absolutePath == file.absolutePath }) {
                        queuedFiles.add(file)
                    }
                    log("staged ${file.name} (${file.length()} bytes)")
                }
                if (goToDevice && queuedFiles.isNotEmpty()) screen = "device"
            } catch (t: Throwable) {
                log("file copy failed: ${t.message}")
            } finally {
                staging = false
            }
        }
    }

    fun tapPickEntry(entry: PickEntry) {
        if (staging) return
        if (entry.isDir) {
            pickBucket = entry.path ?: entry.name
            pickKind = "Bucket"
            return
        }
        val uri = entry.uri ?: return
        // Single tap = send this file: replace anything staged
        // before (e.g. after backing out of Choose device).
        queuedFiles.clear()
        stageUris(listOf(uri))
    }

    fun togglePickChecked(entry: PickEntry) {
        val uri = entry.uri ?: return
        if (pickChecked.contains(uri)) pickChecked.remove(uri) else pickChecked.add(uri)
    }

    /** Device-screen tap: sending starts immediately, no second button. */
    fun sendStagedTo(p: PeerUi) {
        pickPeer(p)
        if (queuedFiles.isEmpty()) {
            screen = "pick"
            return
        }
        sendOutcome = null
        transferActive = true
        screen = "sending"
        startSendPathsService(
            context,
            queuedFiles.map { it.absolutePath },
            peer.trim(),
            expectedFp(context),
            peerLabel = p.label.substringBefore(" (").ifBlank { peer.trim() },
        )
        log("send queued -> ${peer.trim()} (service, ${queuedFiles.size} file(s))")
    }

    fun startLanReceive() {
        val dir = File(context.filesDir, "incoming").apply { mkdirs() }
        val intent = Intent(context, TransferService::class.java).apply {
            action = TransferService.ACTION_SERVE
            putExtra(TransferService.EXTRA_DIR, dir.absolutePath)
        }
        try {
            ContextCompat.startForegroundService(context, intent)
            lanReceiving = true
            log("ready to receive")
        } catch (t: Throwable) {
            log("receive start failed: ${t.message}")
        }
    }

    // Screen-entry service control (SFTTV: nothing runs unasked):
    // Receive starts waiting, Device starts looking for devices, and
    // arriving Home stops leftovers (e.g. discovery from an abandoned
    // send) so no notification lingers — unless the user explicitly
    // chose to keep waiting to receive or a send is still running.
    LaunchedEffect(screen) {
        when (screen) {
            "receive" -> {
                // Re-entering Receive = the user wants to wait again:
                // cancel any pending stop-after-transfer from Back.
                stopWaitingAfterReceive = false
                if (!lanReceiving) startLanReceive()
            }
            "device" -> ensureDiscover()
            "home" -> if (!lanReceiving && !wanReceiving && !sending &&
                !transferActive && transferProgress < 0f
            ) {
                context.stopService(Intent(context, TransferService::class.java))
            }
        }
    }

    // System Back follows the on-screen back buttons on every
    // screen. On Home it asks first (exit confirmation). Leaving
    // Sending/Receive mid-transfer keeps the transfer running via
    // the foreground service — the Home cleanup above only stops
    // leftovers, never an active transfer.
    BackHandler(enabled = true) {
        when {
            advanced -> advanced = false
            screen == "home" -> showExitConfirm = true
            screen == "pick" -> when {
                pickKind == "Bucket" -> pickKind = "Folders"
                pickKind != null -> pickKind = null
                else -> screen = "home"
            }
            screen == "device" ->
                screen = if (queuedFiles.isEmpty()) "home" else "pick"
            screen == "sending" -> {
                if (sendOutcome == "done") queuedFiles.clear()
                screen = "home"
            }
            screen == "receive" -> leaveReceive()
            screen == "settings" -> screen = "home"
            screen == "history" -> screen = "home"
            screen == "otherways" -> screen = "device"
            screen == "far" -> screen = farBack
            else -> screen = "home"
        }
    }

    if (showExitConfirm) {
        ExitConfirmDialog(
            transferActive = transferActive || lanReceiving || wanReceiving ||
                sending || transferProgress >= 0f,
            reduceMotion = reduceMotion,
            onDismiss = { showExitConfirm = false },
            onConfirm = {
                showExitConfirm = false
                context.findActivity()?.finish()
            },
        )
    }

    if (showClearHistory) {
        GlassDialog(
            reduceMotion = reduceMotion,
            onDismiss = { showClearHistory = false },
        ) {
            Text(
                "Clear history?",
                style = MaterialTheme.typography.headlineSmall,
                color = MaterialTheme.colorScheme.onSurface,
            )
            Spacer(Modifier.height(SpaceTitleToSub))
            Text(
                "This removes the list of past transfers on this " +
                    "device. Files already sent or received are not affected.",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(SpaceSection))
            Row(horizontalArrangement = Arrangement.spacedBy(SpaceItem)) {
                Button(
                    onClick = { showClearHistory = false },
                    modifier = Modifier.weight(1f).height(ButtonHeight),
                    shape = RoundedCornerShape(20.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.surfaceVariant,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                    ),
                ) { Text("Cancel") }
                Button(
                    onClick = {
                        TransferHistory.clear()
                        showClearHistory = false
                    },
                    modifier = Modifier.weight(1f).height(ButtonHeight),
                    shape = RoundedCornerShape(20.dp),
                ) { Text("Clear") }
            }
        }
    }

    /** Open a staging file in its app. Call on the Main thread. */
    fun openStagingFile(file: File) {
        try {
            val uri = FileProvider.getUriForFile(
                context, "dev.easytransfer.fileprovider", file,
            )
            val mime = MimeTypeMap.getSingleton()
                .getMimeTypeFromExtension(file.extension.lowercase(Locale.US))
                ?: "*/*"
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, mime)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            context.startActivity(intent)
        } catch (t: Throwable) {
            log("open failed: ${t.message}")
        }
    }

    /** Open the most recently received file (staging dir) in its app. */
    fun openLatestReceived() {
        scope.launch(Dispatchers.IO) {
            val dir = File(context.filesDir, "incoming")
            val latest = dir.listFiles()
                ?.filter { it.isFile && !it.name.endsWith(".et-partial") && !it.name.endsWith(".et-bitmap") }
                ?.maxByOrNull { it.lastModified() }
            withContext(Dispatchers.Main) {
                if (latest == null) {
                    log("No file to open here — check your receive folder")
                    return@withContext
                }
                openStagingFile(latest)
            }
        }
    }

    /**
     * Open a file recorded in History: the staging copy while it is
     * still there, else the copy in the SAF receive folder. Anything
     * else (moved/deleted since) just logs — History is a journal,
     * not a file manager.
     */
    fun openHistoryReceived(entry: HistoryEntry) {
        val raw = entry.files.firstOrNull() ?: return
        val name = raw.substringAfterLast('/').substringAfterLast('\\')
        if (name.isBlank()) return
        scope.launch(Dispatchers.IO) {
            val staged = File(context.filesDir, "incoming/$name")
            if (staged.isFile) {
                withContext(Dispatchers.Main) { openStagingFile(staged) }
                return@launch
            }
            val treeStr = prefs.getString(TransferService.KEY_SAF_TREE, null)
            val doc = treeStr?.let { runCatching { Uri.parse(it) }.getOrNull() }
                ?.let { runCatching { DocumentFile.fromTreeUri(context, it) }.getOrNull() }
                ?.let { runCatching { it.findFile(name) }.getOrNull() }
            withContext(Dispatchers.Main) {
                if (doc == null) {
                    log("That file is not here anymore — check your receive folder")
                    return@withContext
                }
                try {
                    val mime = MimeTypeMap.getSingleton()
                        .getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase(Locale.US))
                        ?: "*/*"
                    val intent = Intent(Intent.ACTION_VIEW).apply {
                        setDataAndType(doc.uri, mime)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    context.startActivity(intent)
                } catch (t: Throwable) {
                    log("open failed: ${t.message}")
                }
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
                    receiveFolder = receiveFolderPath(context)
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
            // Share entry (SFTTV-style): stage the shared file, then the
            // device list — the file is already picked, tap the laptop.
            stageUris(listOf(uri))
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
                        screen = if (queuedFiles.isNotEmpty()) "device" else "home"
                    }
                    else -> log("That code didn't work. Try scanning it again.")
                }
            }
            .addOnFailureListener { e -> log("Code scan didn't work: ${e.message}") }
            .addOnCanceledListener { log("Code scan stopped.") }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            // Browse fallback / Advanced pick: stage the file. In Simple
            // flow the device list follows; in Advanced tools with a peer
            // already set, sending starts right away (old behavior).
            if (advanced && peer.isNotBlank()) {
                prepareAndQueueSend(
                    work = {
                        withContext(Dispatchers.IO) { copyPicked(context, uri) }
                            .also { log("picked ${it.name} (${it.length()} bytes)") }
                    },
                    label = "picked"
                )
            } else {
                stageUris(listOf(uri))
            }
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
    fun tapDeviceSend(p: PeerUi) = sendStagedTo(p)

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
    // Exit-modal backdrop: while the confirmation is up, the
    // whole screen behind it blurs; the dialog window above
    // stays transparent so the frost shows through around
    // the card. (API 31+ RenderEffect blur; older versions
    // fall back to the dialog's own scrim.)
    Box(
        modifier = Modifier
            .fillMaxSize()
            .then(if (showExitConfirm) Modifier.blur(18.dp) else Modifier),
    ) {
    // Ambient colour bloom behind the dot grid: translucent
    // glass panels blur over it, giving the flat screens depth.
    AmbientBloom(reduceMotion)
    // Fixed dot-grid backdrop (concept glass field); the scrollable
    // column below is transparent so tiles float over it.
    DotGridBackdrop(Modifier.fillMaxSize())
    // Paired enter/exit screen transitions (forward / back / sheet),
    // direction from flow depth. Each destination gets its own
    // scroll state so positions never leak between screens.
    val navKey = if (advanced) "advanced" else screen
    AnimatedContent(
        targetState = navKey,
        modifier = Modifier.fillMaxSize(),
        transitionSpec = {
            screenTransitionSpec(initialState, targetState, reduceMotion)
        },
        label = "screenNav",
    ) { key ->
    val screenScroll = remember(key) { ScrollState(0) }
    // Fixed-viewport screens fill the inset column with weighted
    // children (the bottom gap is the same 24dp gutter everywhere);
    // tall/list screens pin their header (back chip + title) and
    // scroll only the body below it.
    val isFixedLayout = when (key) {
        "home" -> true
        "pick" -> pickKind == null
        "sending" -> true
        "receive" -> true
        "device" -> true
        else -> false
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(
                start = SpaceScreen,
                end = SpaceScreen,
                top = SpaceTop,
                bottom = if (isFixedLayout) SpaceScreen else 0.dp,
            )
    ) {
        if (key != "advanced") {
            when (key) {
                // SFTTV-style stepwise flow; "far" opens only from the
                // device screen's Other ways line.


                "home" -> {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        EtLogo(sizeDp = 44)
                        Spacer(Modifier.size(12.dp))
                        Text(
                            "easytransfer",
                            style = MaterialTheme.typography.titleMedium.copy(
                                fontFamily = DotoFamily,
                                fontWeight = FontWeight.Bold,
                                fontSize = 19.sp,
                            ),
                            letterSpacing = 1.sp,
                        )
                        Spacer(Modifier.weight(1f))
                        CircleChip(
                            onClick = { screen = "history" },
                            description = "History",
                        ) {
                            EtIcon("history", size = 24)
                        }
                        Spacer(Modifier.size(4.dp))
                        CircleChip(
                            onClick = { screen = "settings" },
                            description = "Settings",
                        ) {
                            EtIcon("gear", size = 24)
                        }
                    }
                    Spacer(Modifier.height(SpaceSubToContent))
                    // SFTTV-style full-height tiles: the two buttons
                    // ARE the screen and share the remaining viewport
                    // height (fixed layout above).
                    Column(Modifier.fillMaxWidth().weight(1f)) {
                        HomeTile(
                            title = "SEND",
                            sub = "Pick a file · tap a device",
                            icon = "send",
                            filled = true,
                            staggerIndex = 0,
                            modifier = Modifier.fillMaxWidth().weight(1f),
                            onClick = {
                                ensureDiscover()
                                ensureMediaPerms()
                                // Always start at Pick a file: a queue
                                // left over from an abandoned send must
                                // never jump straight to Choose device.
                                queuedFiles.clear()
                                pickKind = null
                                pickBucket = ""
                                pickChecked.clear()
                                screen = "pick"
                            },
                        )
                        Spacer(Modifier.height(12.dp))
                        HomeTile(
                            title = "RECEIVE",
                            sub = "Files come here",
                            icon = "receive",
                            filled = false,
                            staggerIndex = 1,
                            modifier = Modifier.fillMaxWidth().weight(1f),
                            onClick = {
                                recvDoneText = null
                                screen = "receive"
                            },
                        )
                    }
                }
                "pick" -> {
                    BackChip(onClick = {
                        when {
                            pickKind == null -> screen = "home"
                            pickKind == "Bucket" -> pickKind = "Folders"
                            else -> pickKind = null
                        }
                    })
                    Spacer(Modifier.height(SpaceAfterHeader))
                    val pickScreenTitle = when (pickKind) {
                        null -> "Pick a file"
                        "Folders" -> "All folders"
                        "Bucket" -> pickBucket
                        else -> pickKind ?: "Pick a file"
                    }
                    // Pixelated (Doto) titles on the picker: big on the
                    // hub, slightly smaller inside a category/folder.
                    if (pickKind == null) {
                        Text(
                            "Pick a file",
                            style = MaterialTheme.typography.headlineLarge.copy(
                                fontFamily = DotoFamily,
                                fontWeight = FontWeight.Bold,
                                fontSize = 42.sp,
                                lineHeight = 46.sp,
                            ),
                        )
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Text(
                            "Tap where your files are.",
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(SpaceSubToContent))
                    } else {
                        Text(
                            pickScreenTitle,
                            style = MaterialTheme.typography.headlineMedium.copy(
                                fontFamily = DotoFamily,
                                fontWeight = FontWeight.Bold,
                                fontSize = 32.sp,
                                lineHeight = 36.sp,
                            ),
                            maxLines = 2,
                        )
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Text(
                            when (pickKind) {
                                "Photos" -> "Tap a photo to send it now."
                                "Videos" -> "Tap a video to send it now."
                                "Folders" -> "Tap a folder to open it."
                                else -> "Tap a file to send it now."
                            },
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (pickKind == null) {
                        // Bento board: two big tiles, one wide tile,
                        // two smaller tiles — five places, one glance.
                        // Rows share the hub's remaining viewport
                        // height by weight (fixed layout above), so
                        // "Browse any file…" pins to the same 24dp
                        // bottom gutter on every device.
                        Column(Modifier.fillMaxWidth().weight(1f)) {
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(SpaceItem),
                            modifier = Modifier.fillMaxWidth().weight(1.15f),
                        ) {
                            PickCategoryTile(
                                "image", "Photos", 24, 0, 0,
                                Modifier.weight(1f).fillMaxHeight(),
                            ) {
                                pickChecked.clear()
                                pickBucket = ""
                                pickKind = "Photos"
                            }
                            PickCategoryTile(
                                "video", "Videos", 24, 0, 1,
                                Modifier.weight(1f).fillMaxHeight(),
                            ) {
                                pickChecked.clear()
                                pickBucket = ""
                                pickKind = "Videos"
                            }
                        }
                        Spacer(Modifier.height(SpaceItem))
                        PickCategoryTile(
                            "download", "Downloads", 28, 0, 2,
                            Modifier.fillMaxWidth().weight(0.65f),
                        ) {
                            pickChecked.clear()
                            pickBucket = ""
                            pickKind = "Downloads"
                        }
                        Spacer(Modifier.height(SpaceItem))
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(SpaceItem),
                            modifier = Modifier.fillMaxWidth().weight(0.85f),
                        ) {
                            PickCategoryTile(
                                "file", "Documents", 21, 0, 3,
                                Modifier.weight(1f).fillMaxHeight(),
                            ) {
                                pickChecked.clear()
                                pickBucket = ""
                                pickKind = "Documents"
                            }
                            PickCategoryTile(
                                "folder", "All folders", 19, 0, 4,
                                Modifier.weight(1f).fillMaxHeight(),
                            ) {
                                pickChecked.clear()
                                pickBucket = ""
                                pickKind = "Folders"
                            }
                        }
                        Spacer(Modifier.height(SpaceItem))
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            TextButton(onClick = { picker.launch(arrayOf("*/*")) }) {
                                Text("Browse any file…")
                            }
                        }
                        }
                    } else {
                    // Category/folder list: the header above stays
                    // pinned; only this body scrolls.
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .verticalScroll(screenScroll)
                            .padding(top = SpaceSubToContent, bottom = SpaceScreen),
                    ) {
                    if (pickLoading) {
                        PickSkeleton(
                            grid = pickKind == "Photos" || pickKind == "Videos",
                            reduceMotion = reduceMotion,
                        )
                    } else if (pickEntries.isEmpty()) {
                        if ((pickKind == "Photos" || pickKind == "Videos") && !hasMediaPerms()) {
                            Surface(
                                shape = RoundedCornerShape(24.dp),
                                color = glassTint(),
                                border = glassBorder(),
                                modifier = Modifier.fillMaxWidth()
                                    .premiumShadow(24.dp, ShadowTier.Card),
                            ) {
                                Box {
                                    SurfaceGradientOverlay(24.dp)
                                Column(Modifier.padding(24.dp)) {
                                    EtIcon(
                                        if (pickKind == "Videos") "video" else "image",
                                        size = 34,
                                    )
                                    Spacer(Modifier.height(SpaceItem))
                                    Text(
                                        "EasyTransfer needs permission to show your " +
                                            "photos and videos. You can still use Browse below.",
                                        style = MaterialTheme.typography.bodyLarge,
                                    )
                                    Spacer(Modifier.height(SpaceSubToContent))
                                    Button(
                                        onClick = { ensureMediaPerms() },
                                        modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                        shape = RoundedCornerShape(20.dp),
                                    ) { Text("Allow") }
                                }
                                }
                            }
                        } else {
                            Text(
                                "No files here.",
                                style = MaterialTheme.typography.bodyLarge,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    } else {
                        if (pickKind == "Photos" || pickKind == "Videos") {
                            // Full-bleed mosaic: tap a picture to send
                            // it now; square / long-press picks more.
                            pickEntries.chunked(3).forEachIndexed { rowIndex, rowEntries ->
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    rowEntries.forEachIndexed { colIndex, entry ->
                                        val checked = entry.uri != null &&
                                            pickChecked.contains(entry.uri)
                                        PickThumb(
                                            entry = entry,
                                            checked = checked,
                                            isVideo = pickKind == "Videos",
                                            modifier = Modifier
                                                .weight(1f)
                                                .StaggerIn(minOf(rowIndex * 3 + colIndex, 8)),
                                            onTap = { tapPickEntry(entry) },
                                            onToggle = { togglePickChecked(entry) },
                                        )
                                    }
                                    repeat(3 - rowEntries.size) {
                                        Spacer(Modifier.weight(1f))
                                    }
                                }
                                if (rowIndex < pickEntries.chunked(3).lastIndex) {
                                    Spacer(Modifier.height(SpaceTitleToSub))
                                }
                            }
                        } else if (pickKind == "Folders") {
                            // Two-column board of folder tiles.
                            pickEntries.chunked(2).forEachIndexed { rowIndex, rowEntries ->
                                Row(horizontalArrangement = Arrangement.spacedBy(SpaceItem)) {
                                    rowEntries.forEachIndexed { colIndex, entry ->
                                        Surface(
                                            onClick = { tapPickEntry(entry) },
                                            shape = RoundedCornerShape(24.dp),
                                            color = glassTint(),
                                            border = glassBorder(),
                                            modifier = Modifier
                                                .weight(1f)
                                                .height(120.dp)
                                                .premiumShadow(24.dp, ShadowTier.Card)
                                                .StaggerIn(minOf(rowIndex * 2 + colIndex, 8)),
                                        ) {
                                            Box(Modifier.fillMaxSize()) {
                                                SurfaceGradientOverlay(24.dp)
                                            Column(
                                                Modifier
                                                    .fillMaxSize()
                                                    .padding(SpaceScreen),
                                            ) {
                                                EtIcon("folder", size = 32)
                                                Spacer(Modifier.weight(1f))
                                                Text(
                                                    entry.name,
                                                    style = MaterialTheme.typography.titleMedium,
                                                    maxLines = 2,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            }
                                            }
                                        }
                                    }
                                    repeat(2 - rowEntries.size) {
                                        Spacer(Modifier.weight(1f))
                                    }
                                }
                                if (rowIndex < pickEntries.chunked(2).lastIndex) {
                                    Spacer(Modifier.height(SpaceItem))
                                }
                            }
                        } else {
                            // Open editorial list on the dot grid:
                            // bare glyph, name, tiny uppercase size,
                            // hairline separators, square marker.
                            pickEntries.forEachIndexed { index, entry ->
                                val checked = entry.uri != null &&
                                    pickChecked.contains(entry.uri)
                                Column(
                                    Modifier
                                        .fillMaxWidth()
                                        .StaggerIn(minOf(index, 8)),
                                ) {
                                    Row(
                                        Modifier
                                            .fillMaxWidth()
                                            .combinedClickable(
                                                onClick = { tapPickEntry(entry) },
                                                onLongClick = {
                                                    if (!entry.isDir) togglePickChecked(entry)
                                                },
                                            )
                                            .padding(vertical = CardPadV, horizontal = 0.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        EtIcon(
                                            if (entry.isDir) {
                                                "folder"
                                            } else {
                                                fileIconForName(entry.name)
                                            },
                                            size = 28,
                                        )
                                        Spacer(Modifier.size(IconGap))
                                        Column(Modifier.weight(1f)) {
                                            Text(
                                                entry.name,
                                                style = MaterialTheme.typography.titleMedium.copy(
                                                    fontWeight = if (checked) {
                                                        FontWeight.SemiBold
                                                    } else {
                                                        FontWeight.Medium
                                                    },
                                                ),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            Spacer(Modifier.height(2.dp))
                                            Text(
                                                if (entry.isDir) {
                                                    "Folder"
                                                } else {
                                                    formatPickSize(entry.size).uppercase()
                                                },
                                                style = MaterialTheme.typography.labelSmall.copy(
                                                    letterSpacing = 0.7.sp,
                                                    fontWeight = FontWeight.Medium,
                                                ),
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                        Spacer(Modifier.size(12.dp))
                                        if (entry.isDir) {
                                            EtIcon(
                                                "chevron-right", size = 22,
                                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        } else {
                                            PickSelectSquare(checked) {
                                                togglePickChecked(entry)
                                            }
                                        }
                                    }
                                    HorizontalDivider(
                                        color = MaterialTheme.colorScheme.outline.copy(alpha = 0.35f),
                                    )
                                }
                            }
                        }
                        if (pickKind == "Photos" || pickKind == "Videos" ||
                            pickKind == "Downloads" || pickKind == "Documents" || pickKind == "Bucket"
                        ) {
                            Spacer(Modifier.height(SpaceTitleToSub))
                            Text(
                                "Tap the square — or press and hold — to pick more than one.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    // The pinned Next bar (overlay at the screen
                    // bottom) handles both multi-pick Next and the
                    // staging state; leave room so it never covers
                    // the last row or the Browse link.
                    if (pickChecked.isNotEmpty() || staging) {
                        Spacer(Modifier.height(96.dp))
                    }
                    Spacer(Modifier.height(SpaceItem))
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        TextButton(onClick = { picker.launch(arrayOf("*/*")) }) {
                            Text("Browse any file…")
                        }
                    }
                    }
                    }
                }
                "device" -> {
                    BackChip(onClick = {
                        screen = if (queuedFiles.isEmpty()) "home" else "pick"
                    })
                    Spacer(Modifier.height(SpaceAfterHeader))
                    Text(
                        "Choose device",
                        style = MaterialTheme.typography.headlineMedium.copy(
                            fontFamily = DotoFamily,
                            fontWeight = FontWeight.Bold,
                            fontSize = 32.sp,
                            lineHeight = 36.sp,
                        ),
                    )
                    val totalBytes = queuedFiles.sumOf { it.length() }
                    // What is about to go: one frosted card with every
                    // queued file listed (the list scrolls inside the
                    // card once it has more than ~3 rows).
                    if (queuedFiles.isNotEmpty()) {
                        Spacer(Modifier.height(SpaceSubToContent))
                        Surface(
                            shape = RoundedCornerShape(24.dp),
                            color = glassTint(),
                            border = glassBorder(),
                            modifier = Modifier.fillMaxWidth()
                                .premiumShadow(24.dp, ShadowTier.Card),
                        ) {
                            Box {
                                SurfaceGradientOverlay(24.dp, Modifier.matchParentSize())
                                Column(
                                    Modifier.padding(
                                        horizontal = CardPadH,
                                        vertical = CardPadV,
                                    ),
                                ) {
                                    Row(
                                        Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            "FILES TO SEND",
                                            style = MaterialTheme.typography.labelSmall.copy(
                                                letterSpacing = 0.9.sp,
                                                fontWeight = FontWeight.SemiBold,
                                            ),
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Spacer(Modifier.weight(1f))
                                        Text(
                                            "${queuedFiles.size} " +
                                                (if (queuedFiles.size == 1) "file" else "files") +
                                                if (totalBytes > 0) {
                                                    " · ${formatPickSize(totalBytes)}"
                                                } else {
                                                    ""
                                                },
                                            style = MaterialTheme.typography.labelSmall.copy(
                                                letterSpacing = 0.5.sp,
                                            ),
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Spacer(Modifier.height(SpaceTitleToSub))
                                    Column(
                                        Modifier
                                            .fillMaxWidth()
                                            .heightIn(max = 156.dp)
                                            .verticalScroll(rememberScrollState()),
                                    ) {
                                        queuedFiles.forEachIndexed { index, file ->
                                            Row(
                                                Modifier
                                                    .fillMaxWidth()
                                                    .padding(vertical = 5.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                            ) {
                                                EtIcon(fileIconForName(file.name), size = 22)
                                                Spacer(Modifier.size(IconGap))
                                                Text(
                                                    file.name,
                                                    style = MaterialTheme.typography.bodyLarge.copy(
                                                        fontWeight = FontWeight.Medium,
                                                    ),
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                    modifier = Modifier.weight(1f),
                                                )
                                                Spacer(Modifier.size(10.dp))
                                                Text(
                                                    formatPickSize(file.length()).uppercase(),
                                                    style = MaterialTheme.typography.labelSmall.copy(
                                                        letterSpacing = 0.5.sp,
                                                        fontWeight = FontWeight.Medium,
                                                    ),
                                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                )
                                            }
                                            if (index < queuedFiles.lastIndex) {
                                                HorizontalDivider(
                                                    color = MaterialTheme.colorScheme.outline
                                                        .copy(alpha = 0.30f),
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    val mergedDevices = discovered +
                        recentPeers.filter { r -> discovered.none { it.address == r.address } }
                    val nearbyLabel: @Composable () -> Unit = {
                        Text(
                            "NEARBY DEVICES",
                            style = MaterialTheme.typography.labelSmall.copy(
                                letterSpacing = 0.9.sp,
                                fontWeight = FontWeight.SemiBold,
                            ),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                    if (mergedDevices.isEmpty()) {
                        // Empty state fills the flexible middle so the
                        // screen stays balanced top to bottom.
                        Column(
                            Modifier.fillMaxWidth().weight(1f),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            nearbyLabel()
                            Spacer(Modifier.height(SpaceSubToContent))
                            SearchPulse()
                            Spacer(Modifier.height(SpaceItem))
                            Text(
                                "Looking for devices…",
                                style = MaterialTheme.typography.titleMedium.copy(
                                    fontWeight = FontWeight.SemiBold,
                                ),
                                textAlign = TextAlign.Center,
                            )
                            Spacer(Modifier.height(4.dp))
                            Text(
                                "Make sure your laptop is open and on the same Wi-Fi.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                            )
                            Spacer(Modifier.height(SpaceSubToContent))
                            Button(
                                onClick = { ensureDiscover() },
                                modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                            ) { Text("Look again", style = MaterialTheme.typography.titleMedium) }
                        }
                    } else {
                        // Centred when the list is short, scrolls inside
                        // the middle band when there are many devices.
                        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f)) {
                            Column(
                                Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = maxHeight)
                                    .verticalScroll(rememberScrollState()),
                                verticalArrangement = Arrangement.Center,
                            ) {
                                nearbyLabel()
                                Spacer(Modifier.height(SpaceTitleToSub))
                                mergedDevices.forEachIndexed { index, p ->
                                    val name = p.label.substringBefore(" (").ifBlank { p.label }
                                    val kind = deviceKind(p.label)
                                    val kindLabel = kind.replaceFirstChar { it.uppercase() }
                                    val isDiscovered =
                                        discovered.any { it.address == p.address }
                                    // Pop in staggered as devices are discovered.
                                    Box(Modifier.StaggerIn(index)) {
                                        DeviceCardRow(
                                            kind = kind,
                                            name = name,
                                            sub = if (isDiscovered) {
                                                kindLabel
                                            } else {
                                                "Recent · $kindLabel"
                                            },
                                            selected = false,
                                            onClick = { sendStagedTo(p) },
                                        )
                                    }
                                    if (index < mergedDevices.lastIndex) {
                                        Spacer(Modifier.height(SpaceItem))
                                    }
                                }
                            }
                        }
                    }
                    // Always reachable: the Far-away / hotspot / QR
                    // options no longer disappear once a device shows up.
                    Spacer(Modifier.height(SpaceItem))
                    Button(
                        onClick = { screen = "otherways" },
                        modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        shape = RoundedCornerShape(20.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.surfaceVariant,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        ),
                    ) { Text("Other ways to connect", style = MaterialTheme.typography.titleMedium) }
                }
                "sending" -> {
                    val peerName = (discovered + recentPeers)
                        .firstOrNull { it.address == peer }
                        ?.label?.substringBefore(" (")?.takeIf { it.isNotBlank() }
                        ?: "your other device"
                    val filesSummary = if (queuedFiles.size == 1) {
                        queuedFiles.first().name
                    } else {
                        "${queuedFiles.size} files"
                    }
                    val totalBytes = queuedFiles.sumOf { it.length() }
                    when (sendOutcome) {
                        "done" -> {
                            // Hero centred in the free space, chip
                            // under it, actions anchored at the
                            // bottom thumb zone (fixed layout).
                            Column(Modifier.fillMaxWidth().weight(1f)) {
                                Box(
                                    Modifier.fillMaxWidth().weight(1f),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Column(
                                        Modifier.fillMaxWidth(),
                                        horizontalAlignment = Alignment.CenterHorizontally,
                                    ) {
                                        DoneHero(reduceMotion, sizeDp = 224)
                                        Spacer(Modifier.height(SpaceTitleToSub))
                                        DoneWord(reduceMotion)
                                        Spacer(Modifier.height(CardPadH))
                                        AnimIn(delayMs = 850) {
                                        Surface(
                                            shape = RoundedCornerShape(20.dp),
                                            color = glassTint(),
                                            border = glassBorder(),
                                            modifier = Modifier.fillMaxWidth()
                                                .premiumShadow(20.dp, ShadowTier.Card),
                                        ) {
                                            Box {
                                                SurfaceGradientOverlay(
                                                    20.dp,
                                                    Modifier.matchParentSize(),
                                                )
                                                Row(
                                                    Modifier.padding(horizontal = CardPadH, vertical = CardPadV),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                ) {
                                                    EtIcon(
                                                        if (queuedFiles.size == 1) {
                                                            fileIconForName(filesSummary)
                                                        } else {
                                                            "file"
                                                        },
                                                        size = 28,
                                                    )
                                                    Spacer(Modifier.size(IconGap))
                                                    Column(Modifier.weight(1f)) {
                                                        Text(
                                                            filesSummary,
                                                            style = MaterialTheme.typography.titleMedium.copy(
                                                                fontWeight = FontWeight.SemiBold,
                                                            ),
                                                            maxLines = 1,
                                                            overflow = TextOverflow.Ellipsis,
                                                        )
                                                        Spacer(Modifier.height(2.dp))
                                                        Text(
                                                            ("Sent to $peerName · " +
                                                                formatPickSize(totalBytes)).uppercase(),
                                                            style = MaterialTheme.typography.labelSmall.copy(
                                                                letterSpacing = 0.7.sp,
                                                                fontWeight = FontWeight.Medium,
                                                            ),
                                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                            maxLines = 1,
                                                            overflow = TextOverflow.Ellipsis,
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                        }
                                    }
                                }
                                AnimIn(delayMs = 1000) {
                                Column(Modifier.fillMaxWidth()) {
                                Button(
                                    onClick = {
                                        queuedFiles.clear()
                                        screen = "home"
                                    },
                                    modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                    shape = RoundedCornerShape(20.dp),
                                ) { Text("Home", style = MaterialTheme.typography.titleMedium) }
                                Spacer(Modifier.height(SpaceItem))
                                Button(
                                    onClick = {
                                        queuedFiles.clear()
                                        pickChecked.clear()
                                        pickKind = null
                                        pickBucket = ""
                                        ensureDiscover()
                                        screen = "pick"
                                    },
                                    modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                    shape = RoundedCornerShape(20.dp),
                                    colors = ButtonDefaults.buttonColors(
                                        containerColor = MaterialTheme.colorScheme.surfaceVariant,
                                        contentColor = MaterialTheme.colorScheme.onSurface,
                                    ),
                                ) { Text("Send another file") }
                                }
                                }
                            }
                        }
                        "failed" -> {
                            // Same fixed rhythm as Done: message
                            // centred, actions anchored at bottom.
                            Box(
                                Modifier.fillMaxWidth().weight(1f),
                                contentAlignment = Alignment.Center,
                            ) {
                                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                    Text(
                                        "Didn’t finish",
                                        style = MaterialTheme.typography.headlineMedium.copy(
                                            fontFamily = DotoFamily,
                                            fontWeight = FontWeight.Bold,
                                            fontSize = 32.sp,
                                            lineHeight = 36.sp,
                                        ),
                                        textAlign = TextAlign.Center,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                    Spacer(Modifier.height(SpaceTitleToSub))
                                    Text(
                                        "You can tap Send again — it continues where it stopped.",
                                        style = MaterialTheme.typography.bodyLarge,
                                        textAlign = TextAlign.Center,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }
                            Button(
                                onClick = { screen = "device" },
                                modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                            ) { Text("Try again", style = MaterialTheme.typography.titleMedium) }
                            Spacer(Modifier.height(SpaceItem))
                            Button(
                                onClick = { screen = "home" },
                                modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = MaterialTheme.colorScheme.surfaceVariant,
                                    contentColor = MaterialTheme.colorScheme.onSurface,
                                ),
                            ) { Text("Home") }
                        }
                        else -> {
                            // Full-screen sending layout: back + title +
                            // summary on top, the frosted device card
                            // under them, the adaptive ring centred in
                            // the flexible middle, and "Stop sending"
                            // anchored at the bottom gutter.
                            BackChip(onClick = { screen = "home" })
                            Spacer(Modifier.height(SpaceAfterHeader))
                            Text(
                                "Sending…",
                                style = MaterialTheme.typography.headlineMedium.copy(
                                    fontFamily = DotoFamily,
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 32.sp,
                                    lineHeight = 36.sp,
                                ),
                                textAlign = TextAlign.Center,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Spacer(Modifier.height(SpaceTitleToSub))
                            Text(
                                "$filesSummary to $peerName",
                                style = MaterialTheme.typography.bodyLarge,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Spacer(Modifier.height(SpaceSubToContent))
                            FrostedPanel(Modifier.fillMaxWidth()) {
                                Box(
                                    Modifier.padding(
                                        horizontal = CardPadH,
                                        vertical = CardPadV,
                                    ),
                                ) {
                                    DeviceArt(
                                        left = "phone",
                                        right = deviceKind(
                                            (discovered + recentPeers)
                                                .firstOrNull { it.address == peer }
                                                ?.label ?: "",
                                        ),
                                        leftLabel = TransferService.deviceAlias(context),
                                        rightLabel = peerName,
                                        active = transferProgress >= 0f,
                                    )
                                }
                            }
                            BoxWithConstraints(
                                Modifier.fillMaxWidth().weight(1f),
                                contentAlignment = Alignment.Center,
                            ) {
                                val ringSize = when {
                                    maxHeight >= 240.dp -> 232
                                    maxHeight >= 190.dp -> 200
                                    else -> 160
                                }
                                GlyphRing(
                                    progress = if (transferProgress >= 0f) {
                                        transferProgress.coerceIn(0f, 1f)
                                    } else {
                                        null
                                    },
                                    sizeDp = ringSize,
                                )
                                if (transferProgress >= 0f) {
                                    Text(
                                        "${(transferProgress * 100).toInt()}%",
                                        style = MaterialTheme.typography.headlineLarge.copy(
                                            fontFamily = DotoFamily,
                                        ),
                                    )
                                }
                            }
                            Text(
                                "You can close this and come back.",
                                style = MaterialTheme.typography.bodyLarge,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Spacer(Modifier.height(SpaceItem))
                            Button(
                                onClick = {
                                    val intent = Intent(context, TransferService::class.java).apply {
                                        action = TransferService.ACTION_CANCEL
                                    }
                                    ContextCompat.startForegroundService(context, intent)
                                    log("cancel requested")
                                },
                                modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                shape = RoundedCornerShape(20.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = MaterialTheme.colorScheme.surfaceVariant,
                                    contentColor = MaterialTheme.colorScheme.onSurface,
                                ),
                            ) { Text("Stop sending", style = MaterialTheme.typography.titleMedium) }
                        }
                    }
                }
                "receive" -> {
                    // No back chip on the Done state (explicit
                    // Open/Home actions below; system Back still
                    // leaves via leaveReceive).
                    if (recvDoneText == null) {
                        BackChip(onClick = { leaveReceive() })
                        Spacer(Modifier.height(SpaceAfterHeader))
                    }
                    when {
                        recvDoneText != null -> {
                            Column(Modifier.fillMaxWidth().weight(1f)) {
                                Box(
                                    Modifier.fillMaxWidth().weight(1f),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Column(
                                        Modifier.fillMaxWidth(),
                                        horizontalAlignment = Alignment.CenterHorizontally,
                                    ) {
                                        DoneHero(reduceMotion, sizeDp = 224)
                                        Spacer(Modifier.height(SpaceTitleToSub))
                                        DoneWord(reduceMotion)
                                        Spacer(Modifier.height(SpaceTitleToSub))
                                        Text(
                                            recvDoneText!!,
                                            style = MaterialTheme.typography.bodyLarge,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            textAlign = TextAlign.Center,
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                        Spacer(Modifier.height(CardPadH))
                                        AnimIn(delayMs = 850) {
                                            DestinationBadge("Saved to", receiveFolder)
                                        }
                                    }
                                }
                                AnimIn(delayMs = 1000) {
                                Column(Modifier.fillMaxWidth()) {
                                Button(
                                    onClick = { openLatestReceived() },
                                    modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                    shape = RoundedCornerShape(20.dp),
                                ) { Text("Open", style = MaterialTheme.typography.titleMedium) }
                                Spacer(Modifier.height(SpaceItem))
                                Button(
                                    onClick = { screen = "home" },
                                    modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                    shape = RoundedCornerShape(20.dp),
                                    colors = ButtonDefaults.buttonColors(
                                        containerColor = MaterialTheme.colorScheme.surfaceVariant,
                                        contentColor = MaterialTheme.colorScheme.onSurface,
                                    ),
                                ) { Text("Home") }
                                }
                                }
                            }
                        }
                        transferProgress >= 0f -> {
                            // Full-screen receiving layout: title top,
                            // ring centred in the flexible middle
                            // (fixed layout, adaptive ring size).
                            Column(Modifier.fillMaxWidth().weight(1f)) {
                                Text(
                                    "Receiving…",
                                    style = MaterialTheme.typography.headlineMedium.copy(
                                        fontFamily = DotoFamily,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 32.sp,
                                        lineHeight = 36.sp,
                                    ),
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(SpaceSubToContent))
                                FrostedPanel(Modifier.fillMaxWidth()) {
                                    Box(
                                        Modifier.padding(
                                            horizontal = CardPadH,
                                            vertical = CardPadV,
                                        ),
                                    ) {
                                        DeviceArt(
                                            left = "laptop",
                                            right = "phone",
                                            leftLabel = "Laptop",
                                            rightLabel = TransferService.deviceAlias(context),
                                            active = true,
                                        )
                                    }
                                }
                                BoxWithConstraints(
                                    Modifier.fillMaxWidth().weight(1f),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    val ringSize = when {
                                        maxHeight >= 240.dp -> 232
                                        maxHeight >= 190.dp -> 200
                                        else -> 160
                                    }
                                    GlyphRing(
                                        progress = transferProgress.coerceIn(0f, 1f),
                                        sizeDp = ringSize,
                                    )
                                    Text(
                                        "${(transferProgress * 100).toInt()}%",
                                        style = MaterialTheme.typography.headlineLarge.copy(fontFamily = DotoFamily),
                                    )
                                }
                                Text(
                                    "You can close this and come back.",
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(SpaceItem))
                                DestinationBadge("Files go to", receiveFolder)
                            }
                        }
                        else -> {
                            // Full-screen waiting layout: title block at
                            // the top, the ring centred in the flexible
                            // middle, actions pinned to the bottom
                            // (fixed layout, adaptive ring size).
                            Column(Modifier.fillMaxWidth().weight(1f)) {
                                Text(
                                    "Waiting for files…",
                                    style = MaterialTheme.typography.headlineMedium.copy(
                                        fontFamily = DotoFamily,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 32.sp,
                                        lineHeight = 36.sp,
                                    ),
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(SpaceTitleToSub))
                                Text(
                                    if (lanReceiving) {
                                        "Send from your laptop. Files come here on their own."
                                    } else {
                                        "Tap below, then send from your laptop."
                                    },
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(SpaceSubToContent))
                                FrostedPanel(Modifier.fillMaxWidth()) {
                                    Box(
                                        Modifier.padding(
                                            horizontal = CardPadH,
                                            vertical = CardPadV,
                                        ),
                                    ) {
                                        DeviceArt(
                                            left = "laptop",
                                            right = "phone",
                                            leftLabel = "Laptop",
                                            rightLabel = TransferService.deviceAlias(context),
                                        )
                                    }
                                }
                                BoxWithConstraints(
                                    Modifier.fillMaxWidth().weight(1f),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    val ringSize = when {
                                        maxHeight >= 240.dp -> 232
                                        maxHeight >= 190.dp -> 200
                                        else -> 160
                                    }
                                    GlyphRing(progress = null, sizeDp = ringSize)
                                }
                                if (!lanReceiving) {
                                    Button(
                                        onClick = { startLanReceive() },
                                        modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                                        shape = RoundedCornerShape(20.dp),
                                    ) { Text("Be ready to receive", style = MaterialTheme.typography.titleMedium) }
                                }
                                // No "Stop waiting" button: the back
                                // chip / system Back cancels waiting.
                                Spacer(Modifier.height(SpaceItem))
                                DestinationBadge("Files go to", receiveFolder)
                            }
                        }
                    }
                }
                "otherways" -> {
                    BackChip(onClick = { screen = "device" })
                    Spacer(Modifier.height(SpaceAfterHeader))
                    Text(
                        "Other ways to connect",
                        style = MaterialTheme.typography.headlineMedium,
                    )
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .verticalScroll(screenScroll)
                            .padding(top = SpaceSubToContent, bottom = SpaceScreen),
                    ) {
                    DeviceCardRow(
                        kind = "globe",
                        name = "Far away",
                        sub = "Send over the internet — show a code, no typing",
                        selected = false,
                        onClick = {
                            farBack = "otherways"
                            screen = "far"
                        },
                    )
                    Spacer(Modifier.height(SpaceSubToContent))
                    Text(
                        "Fastest when your laptop is right here: turn on its " +
                            "hotspot, then scan its code here or tap its name " +
                            "when it appears.",
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Spacer(Modifier.height(SpaceItem))
                    if (hotspotSsid.isNotBlank()) {
                        Text(
                            "Laptop hotspot: $hotspotSsid",
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Button(
                            onClick = { requestJoinHotspot() },
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                            shape = RoundedCornerShape(20.dp),
                        ) { Text("Join laptop hotspot") }
                        Spacer(Modifier.height(SpaceItem))
                    }
                    Button(
                        onClick = { startQrScan() },
                        modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        shape = RoundedCornerShape(20.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.surfaceVariant,
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        ),
                    ) { Text("Scan a code") }
                    }
                }
                "settings" -> {
                    // Nothing OS settings: circular back chip, big
                    // title, flat hairline rows — no buttons/cards.
                    BackChip(onClick = { screen = "home" })
                    Spacer(Modifier.height(SpaceAfterHeader))
                    Text(
                        "Settings",
                        style = MaterialTheme.typography.headlineMedium.copy(
                            fontFamily = DotoFamily,
                            fontWeight = FontWeight.Bold,
                            fontSize = 32.sp,
                            lineHeight = 36.sp,
                        ),
                    )
                    Spacer(Modifier.height(SpaceTitleToSub))
                    Text(
                        "Look and folders.",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    val settingsAppearance: @Composable () -> Unit = {
                        Column {
                            SettingsGroupLabel("Appearance")
                            appearancePicker()
                        }
                    }
                    val settingsFiles: @Composable () -> Unit = {
                        Column {
                            SettingsGroupLabel("Files")
                            SettingsRow(
                                icon = "folder",
                                label = "Files go to",
                                sub = receiveFolder,
                                onClick = { treePicker.launch(null) },
                            )
                        }
                    }
                    BoxWithConstraints(
                        Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) {
                        // Only two sparse groups: distribute them across
                        // the viewport with generous gaps so the page
                        // doesn't bunch at the top; scroll on short
                        // viewports.
                        if (maxHeight >= 520.dp) {
                            Column(
                                Modifier
                                    .fillMaxSize()
                                    .padding(top = 20.dp, bottom = SpaceScreen),
                            ) {
                                Spacer(Modifier.weight(0.16f))
                                settingsAppearance()
                                Spacer(Modifier.weight(0.46f))
                                settingsFiles()
                                Spacer(Modifier.weight(0.38f))
                            }
                        } else {
                            Column(
                                Modifier
                                    .fillMaxSize()
                                    .verticalScroll(screenScroll)
                                    .padding(top = SpaceSubToContent, bottom = SpaceScreen),
                            ) {
                                settingsAppearance()
                                Spacer(Modifier.height(32.dp))
                                settingsFiles()
                            }
                        }
                    }
                    // Advanced tools are hidden from Settings: rarely
                    // used, so the full console is reachable only from
                    // the Far-away one-time setup button, where it is
                    // actually needed.
                }
                "history" -> {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        BackChip(onClick = { screen = "home" })
                        Spacer(Modifier.weight(1f))
                        if (historyEntries.isNotEmpty()) {
                            TextButton(onClick = { showClearHistory = true }) {
                                Text(
                                    "Clear history",
                                    style = MaterialTheme.typography.titleSmall,
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(SpaceAfterHeader))
                    Text(
                        "History",
                        style = MaterialTheme.typography.headlineMedium.copy(
                            fontFamily = DotoFamily,
                            fontWeight = FontWeight.Bold,
                            fontSize = 32.sp,
                            lineHeight = 36.sp,
                        ),
                    )
                    Spacer(Modifier.height(SpaceTitleToSub))
                    Text(
                        "Sent and received files.",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .verticalScroll(screenScroll)
                            .padding(top = SpaceSubToContent, bottom = SpaceScreen),
                    ) {
                    if (historyEntries.isEmpty()) {
                        Text(
                            "No transfers yet. Send or receive a file and " +
                                "it shows up here.",
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        historyEntries.forEachIndexed { idx, entry ->
                            HistoryRow(
                                entry = entry,
                                modifier = Modifier.StaggerIn(minOf(idx, 8)),
                            ) {
                                if (entry.direction == "received" && entry.ok) {
                                    openHistoryReceived(entry)
                                }
                            }
                            if (idx < historyEntries.lastIndex) {
                                Spacer(Modifier.height(SpaceItem))
                            }
                        }
                    }
                    }
                }
                "far" -> {
                    BackChip(onClick = { screen = farBack })
                    Spacer(Modifier.height(SpaceAfterHeader))
                    Text("Far away", style = MaterialTheme.typography.headlineMedium)
                    Spacer(Modifier.height(SpaceTitleToSub))
                    Text(
                        "No typing here. Show a code or scan one, pick a file, tap Send.",
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .verticalScroll(screenScroll)
                            .padding(top = SpaceSubToContent, bottom = SpaceScreen),
                    ) {
                    if (signalingUrl.isBlank()) {
                        Text(
                            "Internet sending needs a one-time setup. Tap below, then come back here — after that it is just codes and buttons.",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(SpaceItem))
                        Button(
                            onClick = { advanced = true },
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        ) { Text("Open one-time setup") }
                    } else {
                        Text("Receive from far away", style = MaterialTheme.typography.titleMedium)
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Button(
                            onClick = { generateWanQrPairing() },
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        ) { Text("Show a code for the other device") }
                        if (wanQrBitmap != null) {
                            Spacer(Modifier.height(12.dp))
                            Image(
                                bitmap = wanQrBitmap,
                                contentDescription = "Code for the other device to scan",
                                modifier = Modifier.size(220.dp),
                            )
                        }
                        Spacer(Modifier.height(SpaceItem))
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
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        ) { Text("Be ready to receive from far away") }
                        Spacer(Modifier.height(SpaceItem))
                        Button(
                            onClick = {
                                stopWanServeService(context)
                                log("far receive stop requested")
                            },
                            enabled = wanReceiving,
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        ) { Text("Stop waiting") }
                        Spacer(Modifier.height(SpaceSection))
                        Text("Send to far away", style = MaterialTheme.typography.titleMedium)
                        Spacer(Modifier.height(SpaceTitleToSub))
                        Text(
                            "Scan the code on the other device, then pick a file.",
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Spacer(Modifier.height(SpaceItem))
                        Button(
                            onClick = { startQrScan() },
                            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                        ) { Text("Scan a code") }
                        if (wanRoomHex.isNotBlank() && wanSecretHex.isNotBlank()) {
                            Spacer(Modifier.height(SpaceItem))
                            Button(
                                onClick = { farPicker.launch(arrayOf("*/*")) },
                                enabled = !sending,
                                modifier = Modifier.fillMaxWidth().height(ButtonHeight),
                            ) { Text("Choose a file to send far away") }
                        }
                    }
                    simpleProgress()
                    }
                }

            }
        } else {
        BackChip(onClick = { advanced = false })
        Column(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .verticalScroll(screenScroll)
                .padding(top = SpaceAfterHeader, bottom = SpaceScreen),
        ) {
        Text("Look", style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(SpaceTitleToSub))
        appearancePicker()
        Spacer(Modifier.height(SpaceSection))
        Text("EasyTransfer", style = MaterialTheme.typography.headlineMedium)
        Text(
            "Advanced tools — every setting, in one place.",
            style = MaterialTheme.typography.bodyMedium
        )
        Spacer(Modifier.height(SpaceSubToContent))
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
        Spacer(Modifier.height(SpaceSection))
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
            Text(typedPhraseDisplay, style = MaterialTheme.typography.headlineSmall)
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
        Spacer(Modifier.height(SpaceSection))
        Text("Log", style = MaterialTheme.typography.titleMedium)
        Text(
            logLines.joinToString("\n"),
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.fillMaxWidth()
        )
        Spacer(Modifier.height(SpaceSection))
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
    // Pinned multi-pick Next bar: slides up over the screen
    // bottom while anything is checked (or staging), so Next is
    // always in reach wherever the user scrolled to.
    AnimatedVisibility(
        visible = !advanced && screen == "pick" &&
            (pickChecked.isNotEmpty() || staging),
        enter = if (reduceMotion) {
            fadeIn()
        } else {
            fadeIn() + slideInVertically(initialOffsetY = { it })
        },
        exit = if (reduceMotion) {
            fadeOut()
        } else {
            fadeOut() + slideOutVertically(targetOffsetY = { it })
        },
        modifier = Modifier
            .align(Alignment.BottomCenter)
            .fillMaxWidth()
            .navigationBarsPadding()
            .padding(horizontal = 24.dp, vertical = 16.dp),
    ) {
        Button(
            onClick = {
                val uris = pickChecked.toList()
                pickChecked.clear()
                queuedFiles.clear()
                stageUris(uris)
            },
            enabled = !staging,
            modifier = Modifier.fillMaxWidth().height(ButtonHeight),
            shape = RoundedCornerShape(20.dp),
        ) {
            if (staging) {
                CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    color = MaterialTheme.colorScheme.onPrimary,
                    strokeWidth = 2.5.dp,
                )
                Spacer(Modifier.size(12.dp))
                Text("Getting the file ready…", style = MaterialTheme.typography.titleMedium)
            } else {
                Text("Next (${pickChecked.size})", style = MaterialTheme.typography.titleMedium)
            }
        }
    }
    }
    }
    }

    // Receive confirmation prompt (engine blocks on the bridge latch).
    val prompt by PreparePromptBridge.pending.collectAsState()
    prompt?.let { p ->
        // Confirm-first-time-only: Allow remembers this device in the
        // engine trust store, so later files arrive without a prompt.
        GlassDialog(
            reduceMotion = reduceMotion,
            onDismiss = { PreparePromptBridge.answer(false, remember = false) },
        ) {
            Text(
                "Receive files?",
                style = MaterialTheme.typography.headlineSmall,
                color = MaterialTheme.colorScheme.onSurface,
            )
            Spacer(Modifier.height(SpaceTitleToSub))
            val who = p.request.senderAlias.ifBlank { "unknown device" }
            val via = if (p.request.via == "wan") " · via WAN" else ""
            Text(
                "$who wants to send you files$via.",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(SpaceItem))
            p.request.files.forEach { f ->
                Text(
                    "• ${f.name} — ${String.format(Locale.US, "%.1f", f.size.toDouble() / 1_000_000.0)} MB",
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            }
            Spacer(Modifier.height(SpaceItem))
            Text(
                "${String.format(Locale.US, "%.1f", p.request.totalBytes.toDouble() / 1_000_000.0)} MB in total. " +
                    "Files go to the folder you chose. If nobody taps, this goes away in 2 minutes.",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(SpaceSection))
            Row(horizontalArrangement = Arrangement.spacedBy(SpaceItem)) {
                Button(
                    onClick = { PreparePromptBridge.answer(false, remember = false) },
                    modifier = Modifier.weight(1f).height(ButtonHeight),
                    shape = RoundedCornerShape(20.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.surfaceVariant,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                    ),
                ) { Text("No") }
                Button(
                    onClick = { PreparePromptBridge.answer(true, remember = true) },
                    modifier = Modifier.weight(1f).height(ButtonHeight),
                    shape = RoundedCornerShape(20.dp),
                ) { Text("Allow") }
            }
        }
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

/**
 * Where received files actually end up, as a real path: the SAF
 * folder the user picked, decoded from the tree URI (e.g.
 * /storage/emulated/0/Download/EasyTransfer; removable volumes
 * resolved via StorageManager), or the internal staging dir when
 * no folder was picked — files land there and stay (the service
 * only copies out to a picked SAF folder).
 */
private fun receiveFolderPath(context: Context): String {
    val fallback = File(context.filesDir, "incoming").absolutePath
    val uriStr = context.getSharedPreferences(TransferService.PREFS, Context.MODE_PRIVATE)
        .getString(TransferService.KEY_SAF_TREE, null) ?: return fallback
    return try {
        val docId = DocumentsContract.getTreeDocumentId(Uri.parse(uriStr))
        val volume = docId.substringBefore(":", "")
        val rest = docId.substringAfter(":", "")
        val root = when {
            volume.isBlank() || volume == "primary" -> "/storage/emulated/0"
            else -> {
                val sm = context.getSystemService(StorageManager::class.java)
                val vol = sm?.storageVolumes?.firstOrNull { it.uuid == volume }
                val dir = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    vol?.directory?.absolutePath
                } else {
                    null
                }
                dir ?: "/storage/$volume"
            }
        }
        if (rest.isBlank()) root else "$root/$rest"
    } catch (t: Throwable) {
        fallback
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

/** One row of the in-app file picker. [path] is the bucket name for
 *  folder rows (All folders), unused for media/file rows (uri set). */
private data class PickEntry(
    val name: String,
    val size: Long,
    val uri: Uri?,
    val path: String?,
    val isDir: Boolean,
)

private const val PICK_LIMIT = 200

private fun queryMediaEntries(context: Context, collection: Uri): List<PickEntry> {
    val out = mutableListOf<PickEntry>()
    try {
        context.contentResolver.query(
            collection,
            arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.SIZE),
            null, null,
            "${MediaStore.MediaColumns.DATE_ADDED} DESC",
        )?.use { c ->
            val idIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns._ID)
            val nameIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns.DISPLAY_NAME)
            val sizeIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns.SIZE)
            while (c.moveToNext() && out.size < PICK_LIMIT) {
                out.add(
                    PickEntry(
                        name = c.getString(nameIdx) ?: "file",
                        size = c.getLong(sizeIdx),
                        uri = ContentUris.withAppendedId(collection, c.getLong(idIdx)),
                        path = null,
                        isDir = false,
                    ),
                )
            }
        }
    } catch (t: Throwable) {
        // Permission denied etc.: empty list; the UI points at Browse…
    }
    return out
}

private fun queryBucketEntries(context: Context, bucket: String): List<PickEntry> {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return emptyList()
    val out = mutableListOf<PickEntry>()
    try {
        val collection = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        context.contentResolver.query(
            collection,
            arrayOf(
                MediaStore.MediaColumns._ID,
                MediaStore.MediaColumns.DISPLAY_NAME,
                MediaStore.MediaColumns.SIZE,
            ),
            "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?",
            arrayOf("$bucket/%"),
            "${MediaStore.MediaColumns.DATE_ADDED} DESC",
        )?.use { c ->
            val idIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns._ID)
            val nameIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns.DISPLAY_NAME)
            val sizeIdx = c.getColumnIndexOrThrow(MediaStore.MediaColumns.SIZE)
            while (c.moveToNext() && out.size < PICK_LIMIT) {
                out.add(
                    PickEntry(
                        name = c.getString(nameIdx) ?: "file",
                        size = c.getLong(sizeIdx),
                        uri = ContentUris.withAppendedId(collection, c.getLong(idIdx)),
                        path = null,
                        isDir = false,
                    ),
                )
            }
        }
    } catch (t: Throwable) {
        // See queryMediaEntries.
    }
    return out
}

private fun queryFolderBuckets(context: Context): List<PickEntry> {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return emptyList()
    val seen = LinkedHashSet<String>()
    try {
        val collection = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        context.contentResolver.query(
            collection,
            arrayOf(MediaStore.MediaColumns.RELATIVE_PATH),
            null, null, null,
        )?.use { c ->
            val idx = c.getColumnIndexOrThrow(MediaStore.MediaColumns.RELATIVE_PATH)
            while (c.moveToNext()) {
                val rel = c.getString(idx) ?: continue
                val top = rel.split('/').firstOrNull()?.takeIf { it.isNotBlank() } ?: continue
                seen.add(top)
            }
        }
    } catch (t: Throwable) {
        // Empty: All folders just shows nothing; Browse… still works.
    }
    val preferred = listOf("DCIM", "Pictures", "Download", "Movies", "Music", "Documents")
    val ordered = preferred.filter { it in seen } +
        seen.filter { it !in preferred }.sorted()
    return ordered.map { PickEntry(it, 0, null, it, true) }
}

private fun pickEntriesFor(context: Context, kind: String, bucket: String): List<PickEntry> =
    when (kind) {
        "Photos" -> queryMediaEntries(context, MediaStore.Images.Media.EXTERNAL_CONTENT_URI)
        "Videos" -> queryMediaEntries(context, MediaStore.Video.Media.EXTERNAL_CONTENT_URI)
        "Downloads" -> queryBucketEntries(context, "Download")
        "Documents" -> queryBucketEntries(context, "Documents")
        "Folders" -> queryFolderBuckets(context)
        "Bucket" -> queryBucketEntries(context, bucket)
        else -> emptyList()
    }

/** "Today 14:32" / "Yesterday 09:05" / "3 Dec 14:32" for History rows. */
private fun historyTimeLabel(ts: Long): String {
    if (ts <= 0L) return ""
    val now = Calendar.getInstance()
    fun sameDay(cal: Calendar): Boolean =
        cal.get(Calendar.YEAR) == now.get(Calendar.YEAR) &&
            cal.get(Calendar.DAY_OF_YEAR) == now.get(Calendar.DAY_OF_YEAR)
    val then = Calendar.getInstance().apply { timeInMillis = ts }
    val yesterday = Calendar.getInstance().apply { add(Calendar.DAY_OF_YEAR, -1) }
    val time = SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(ts))
    val isYesterday = then.get(Calendar.YEAR) == yesterday.get(Calendar.YEAR) &&
        then.get(Calendar.DAY_OF_YEAR) == yesterday.get(Calendar.DAY_OF_YEAR)
    return when {
        sameDay(then) -> "Today $time"
        isYesterday -> "Yesterday $time"
        then.get(Calendar.YEAR) == now.get(Calendar.YEAR) ->
            SimpleDateFormat("d MMM HH:mm", Locale.getDefault()).format(Date(ts))
        else -> SimpleDateFormat("d MMM yyyy HH:mm", Locale.getDefault()).format(Date(ts))
    }
}

private fun formatPickSize(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> String.format(Locale.US, "%.1f KB", bytes / 1024.0)
    bytes < 1024 * 1024 * 1024 -> String.format(Locale.US, "%.1f MB", bytes / (1024.0 * 1024))
    else -> String.format(Locale.US, "%.2f GB", bytes / (1024.0 * 1024 * 1024))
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
