//! Generates the Kotlin and Swift sources from the built library. Used by the app builds.

fn main() {
    uniffi::uniffi_bindgen_main();
}
