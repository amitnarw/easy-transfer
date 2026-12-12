package dev.easytransfer

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.documentfile.provider.DocumentFile
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import dev.easytransfer.ffi.engineVersion
import dev.easytransfer.ffi.hashFile
import kotlinx.coroutines.Dispatchers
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
        // Idempotent engine identity init (also done in TransferService):
        // makes the cert fingerprint available before the service starts.
        TransferService.ensureIdentity(this)
        setContent {
            MaterialTheme {
                EasyTransferScreen()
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

@Composable
private fun EasyTransferScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val logLines = remember { mutableStateListOf<String>() }
    var peer by remember { mutableStateOf("192.168.29.103:53317") }
    var receiveFolder by remember { mutableStateOf(safFolderLabel(context)) }
    var sending by remember { mutableStateOf(false) }
    var lastServiceStatus by remember { mutableStateOf("") }

    fun log(msg: String) {
        logLines.add(msg)
    }

    val serviceStatus by TransferService.status.collectAsState()
    val discovered by TransferService.peers.collectAsState()
    val transferProgress by TransferService.progress.collectAsState()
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
        log("engineVersion=$version")
        log("Ready. Same Wi-Fi as PC required.")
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
     */
    fun applyQrPayload(raw: String): Boolean {
        return try {
            if (raw.length > 2048) return false
            val obj = JSONObject(raw)
            if (obj.optInt("v", 0) < 1) return false
            val ip = obj.optString("ip")
            val port = obj.optInt("port", 0)
            if (!Regex("^\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}$").matches(ip)) return false
            if (ip.split('.').any { it.toInt() > 255 }) return false
            if (port !in 1..65535) return false
            peer = "$ip:$port"
            val fp = obj.optString("fp")
            setExpectedFp(context, fp.takeIf { it.isNotBlank() })
            val name = obj.optString("name").ifBlank { "?" }
            log("QR peer: $name -> $peer fp=${fp.take(8)}")
            true
        } catch (t: Throwable) {
            false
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

    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(24.dp)
    ) {
        Text("EasyTransfer", style = MaterialTheme.typography.headlineMedium)
        Text(
            "P1 slice: phone ↔ PC CLI, manual IP",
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
        Button(
            onClick = {
                val options = GmsBarcodeScannerOptions.Builder()
                    .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                    .build()
                GmsBarcodeScanning.getClient(context, options).startScan()
                    .addOnSuccessListener { barcode ->
                        val raw = barcode.rawValue.orEmpty()
                        if (applyQrPayload(raw)) {
                            log("QR peer applied")
                        } else {
                            log("QR rejected: not an EasyTransfer payload")
                        }
                    }
                    .addOnFailureListener { e -> log("QR scan failed: ${e.message}") }
                    .addOnCanceledListener { log("QR scan cancelled") }
            }
        ) { Text("Scan QR") }
        if (transferProgress >= 0f) {
            Spacer(Modifier.height(12.dp))
            LinearProgressIndicator(
                progress = { transferProgress },
                modifier = Modifier.fillMaxWidth()
            )
            Spacer(Modifier.height(4.dp))
            Text(serviceStatus, style = MaterialTheme.typography.bodyMedium)
        }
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
    }

    // Receive confirmation prompt (engine blocks on the bridge latch).
    val prompt by PreparePromptBridge.pending.collectAsState()
    prompt?.let { p ->
        var remember by remember(p.request.transferId) { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = { PreparePromptBridge.answer(false, remember = false) },
            title = { Text("Accept transfer?") },
            text = {
                Column {
                    val who = p.request.senderAlias.ifBlank { "unknown device" }
                    Text("From $who (${p.request.peer})")
                    if (p.request.senderFingerprint.isNotBlank()) {
                        Text("Fingerprint ${p.request.senderFingerprint.take(8)}…")
                    }
                    Spacer(Modifier.height(8.dp))
                    p.request.files.forEach { f ->
                        Text("• ${f.name} — ${String.format(Locale.US, "%.1f", f.size.toDouble() / 1_000_000.0)} MB")
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "Total ${String.format(Locale.US, "%.1f", p.request.totalBytes.toDouble() / 1_000_000.0)} MB" +
                            " · Auto-rejects in 2 minutes"
                    )
                    Row {
                        Checkbox(checked = remember, onCheckedChange = { remember = it })
                        Text("Trust this device")
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { PreparePromptBridge.answer(true, remember = remember) }) {
                    Text("Accept")
                }
            },
            dismissButton = {
                TextButton(onClick = { PreparePromptBridge.answer(false, remember = false) }) {
                    Text("Reject")
                }
            }
        )
    }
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
