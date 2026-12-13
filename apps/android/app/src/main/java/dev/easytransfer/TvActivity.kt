package dev.easytransfer

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import dev.easytransfer.ffi.deviceFingerprint
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.json.JSONObject
import java.io.File
import java.net.Inet4Address
import java.util.Locale

/**
 * Android TV receiver UI: a single overscan-safe screen showing a QR code
 * a sender can scan to learn where to send, a D-pad friendly accept/reject
 * prompt for incoming transfers, and transfer progress. The engine itself
 * lives in [TransferService] (started here with ACTION_SERVE).
 */
class TvActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Publish JNI context for iroh DNS before any endpoint can be
        // bound (idempotent; also done in MainActivity/TransferService —
        // there is no Application subclass, so every entry point's
        // onCreate is an earliest-safe hook and dedupes in NativeBridge).
        NativeBridge.installOnce(this)
        // Idempotent engine identity init (also done in TransferService):
        // the QR payload below carries the engine cert fingerprint.
        TransferService.ensureIdentity(this)
        setContent {
            MaterialTheme {
                TvScreen()
            }
        }
    }
}

@Composable
private fun TvScreen() {
    val context = LocalContext.current
    val status by TransferService.status.collectAsState()
    val progress by TransferService.progress.collectAsState()
    val pending by PreparePromptBridge.pending.collectAsState()

    val fingerprint = remember { runCatching { deviceFingerprint() }.getOrDefault("") }
    val ip = remember { lanIpv4(context) }
    val deviceName = Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android"
    val qrBitmap = remember(ip, fingerprint, deviceName) {
        ip?.let { generateQrBitmap(payloadJson(deviceName, it, fingerprint)) }
    }
    val acceptFocusRequester = remember { FocusRequester() }

    LaunchedEffect(Unit) {
        val dir = File(context.filesDir, "incoming").apply { mkdirs() }
        val intent = Intent(context, TransferService::class.java).apply {
            action = TransferService.ACTION_SERVE
            putExtra(TransferService.EXTRA_DIR, dir.absolutePath)
        }
        ContextCompat.startForegroundService(context, intent)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .onPreviewKeyEvent { event ->
                if (pending != null && event.key == Key.Back && event.type == KeyEventType.KeyDown) {
                    PreparePromptBridge.answer(false)
                    true
                } else {
                    false
                }
            }
            .verticalScroll(rememberScrollState())
            .padding(48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        val prompt = pending
        if (prompt != null) {
            LaunchedEffect(pending) {
                acceptFocusRequester.requestFocus()
            }
            val request = prompt.request
            Card(modifier = Modifier.widthIn(max = 640.dp)) {
                Column(
                    modifier = Modifier.padding(24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    Text("Accept transfer?", style = MaterialTheme.typography.headlineSmall)
                    Spacer(Modifier.height(12.dp))
                    val who = request.senderAlias.ifBlank { "unknown device" }
                    Text("From $who (${request.peer})", style = MaterialTheme.typography.bodyLarge)
                    if (request.senderFingerprint.isNotBlank()) {
                        Text(
                            "Fingerprint ${request.senderFingerprint.take(8)}…",
                            style = MaterialTheme.typography.bodyMedium
                        )
                    }
                    Spacer(Modifier.height(12.dp))
                    request.files.forEach { f ->
                        Text(
                            "• ${f.name} — ${String.format(Locale.US, "%.1f", f.size.toDouble() / 1_000_000.0)} MB",
                            style = MaterialTheme.typography.bodyMedium
                        )
                    }
                    Spacer(Modifier.height(12.dp))
                    Text(
                        "Total ${String.format(Locale.US, "%.1f", request.totalBytes.toDouble() / 1_000_000.0)} MB",
                        style = MaterialTheme.typography.bodyMedium
                    )
                    Text(
                        "Auto-rejects in 2 minutes",
                        style = MaterialTheme.typography.bodyMedium
                    )
                    Spacer(Modifier.height(20.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Button(
                            onClick = { PreparePromptBridge.answer(true, remember = false) },
                            modifier = Modifier.focusRequester(acceptFocusRequester)
                        ) { Text("Accept") }
                        Button(
                            onClick = { PreparePromptBridge.answer(false, remember = false) }
                        ) { Text("Reject") }
                    }
                }
            }
        } else {
            Text("Ready to receive", style = MaterialTheme.typography.headlineLarge)
            Spacer(Modifier.height(24.dp))
            if (ip == null) {
                Text("No network", style = MaterialTheme.typography.bodyLarge)
            } else if (qrBitmap != null) {
                // Height-aware QR size: small landscape screens (phone-as-TV
                // ~360dp) must still fit title + caption (+ progress block).
                val screenHeight = LocalConfiguration.current.screenHeightDp.dp
                val reserved = 120.dp + if (progress >= 0f) 120.dp else 0.dp
                val qrSize = (screenHeight - 96.dp - reserved).coerceIn(120.dp, 320.dp)
                Image(
                    bitmap = qrBitmap,
                    contentDescription = "Receive QR code",
                    modifier = Modifier.size(qrSize)
                )
            }
            Spacer(Modifier.height(16.dp))
            Text(
                if (ip != null) "$deviceName · $ip:${TransferService.PORT}" else "$deviceName · No network",
                style = MaterialTheme.typography.bodyLarge
            )
        }

        if (progress >= 0f) {
            Spacer(Modifier.height(24.dp))
            LinearProgressIndicator(
                progress = { progress },
                modifier = Modifier
                    .fillMaxWidth()
                    .widthIn(max = 640.dp)
            )
            Spacer(Modifier.height(8.dp))
            Text(status, style = MaterialTheme.typography.bodyMedium)
            Spacer(Modifier.height(12.dp))
            Button(
                onClick = {
                    val intent = Intent(context, TransferService::class.java).apply {
                        action = TransferService.ACTION_CANCEL
                    }
                    ContextCompat.startForegroundService(context, intent)
                }
            ) { Text("Cancel") }
        }
    }
}

private fun payloadJson(name: String, ip: String, fingerprint: String): String =
    JSONObject().apply {
        put("v", 1)
        put("name", name)
        put("ip", ip)
        put("port", TransferService.PORT.toInt())
        put("fp", fingerprint)
        put("did", fingerprint)
    }.toString()

private fun generateQrBitmap(payload: String): ImageBitmap? = try {
    val hints = mapOf(
        EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
        EncodeHintType.CHARACTER_SET to "UTF-8"
    )
    val matrix = QRCodeWriter().encode(payload, BarcodeFormat.QR_CODE, 512, 512, hints)
    val bitmap = Bitmap.createBitmap(512, 512, Bitmap.Config.ARGB_8888)
    for (x in 0 until 512) {
        for (y in 0 until 512) {
            bitmap.setPixel(x, y, if (matrix[x, y]) android.graphics.Color.BLACK else android.graphics.Color.WHITE)
        }
    }
    bitmap.asImageBitmap()
} catch (t: Throwable) {
    null
}

private fun lanIpv4(context: Context): String? {
    val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
        ?: return null
    val network = cm.activeNetwork ?: return null
    val props = cm.getLinkProperties(network) ?: return null
    return props.linkAddresses.firstOrNull {
        it.address is Inet4Address && !it.address.isLoopbackAddress
    }?.address?.hostAddress
}
