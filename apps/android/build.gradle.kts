// Placeholder Gradle config for the P1 Android shell.
// Requires: Android SDK + NDK, Rust (`cargo-ndk`), UniFFI bindings.
// See docs/05-architecture.md (FFI rule) and docs/12-roadmap.md P1.
plugins {
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
}
