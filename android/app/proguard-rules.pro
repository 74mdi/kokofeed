# UniFFI loads its classes through JNA.
-keep class com.sun.jna.** { *; }
-keep class dev.pages.kokofeed.** { *; }

# The certificate verifier is called from Rust, so R8 cannot see the call and would strip it.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-dontwarn java.awt.*
