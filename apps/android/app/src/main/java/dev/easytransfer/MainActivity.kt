package dev.easytransfer

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier

/**
 * P1 placeholder shell. Real implementation (docs/12-roadmap.md):
 * - Phone: share-sheet target, SAF save folder, foreground service
 *   (`dataSync`) hosting the Rust engine via UniFFI bindings.
 * - TV: leanback layout (`androidx.tv:tv-material`), D-pad focus,
 *   big QR for pairing, trusted-device auto-accept.
 * UI renders TransferSnapshot only — file bytes never cross into Kotlin.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text("EasyTransfer — P1 shell (engine: Rust via UniFFI)")
                }
            }
        }
    }
}
