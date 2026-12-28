# UniFFI loads its classes through JNA.
-keep class com.sun.jna.** { *; }
-keep class dev.pages.kokofeed.** { *; }

# The certificate verifier is called from Rust, so R8 cannot see the call and would strip it.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-dontwarn java.awt.*


# UniFFI generated bindings extend JNA structures, and R8 renames or removes their fields,
# which makes a structure size zero and kills the process before the first frame.
-keep class uniffi.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { <fields>; }
