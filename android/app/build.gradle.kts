import java.io.File
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.pages.kokofeed"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.pages.kokofeed"
        minSdk = 26
        targetSdk = 34
        // The release workflow passes these, so the APK reports the version it was built from
        // rather than a number someone has to remember to change.
        versionCode = (project.findProperty("kokofeedVersionCode") as String?)?.toInt() ?: 1
        versionName = (project.findProperty("kokofeedVersion") as String?) ?: "0.1.0"
    }

    signingConfigs {
        // Only when the release workflow supplies the keystore. A local build without one stays
        // unsigned, which is what a build from source should be.
        val keystore = System.getenv("KOKOFEED_KEYSTORE")
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("KOKOFEED_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KOKOFEED_KEY_ALIAS")
                keyPassword = System.getenv("KOKOFEED_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        // A debug build installs beside the signed release one instead of replacing it. Without the
        // suffix both are dev.pages.kokofeed under different keys, so testing a change on a device
        // meant uninstalling the release app first and losing the accounts signed in to it, which
        // is a reason to skip the test rather than a fact about the change.
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfigs.findByName("release")?.let { signingConfig = it }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    buildFeatures { compose = true }

    // The native library and the generated Kotlin come from `scripts/build-android.sh`.
    sourceSets["main"].java.srcDir("build/generated/uniffi")
    sourceSets["main"].jniLibs.srcDir("build/generated/jniLibs")
}

/**
 * The native library and its Kotlin bindings come from scripts/build-android.sh. Without this the
 * build reuses whatever android/app/build/generated already holds, which is how an APK ends up
 * with week-old Rust under fresh Kotlin, and nothing in the app or the build says so.
 *
 * The script is the input check as well as the work: when no Rust source, Cargo file or lockfile
 * has changed since it last ran, gradle skips it, so an offline build of the Kotlin alone stays
 * fast. When the core has changed it runs, and a toolchain that cannot build says so in a sentence
 * instead of showing a cargo error from a task nobody asked for.
 */
val repoRoot: File = rootProject.projectDir.parentFile
val nativeLibrary = tasks.register<Exec>("nativeLibrary") {
    description = "Builds the Android native library and its Kotlin bindings from the Rust core."
    group = "build"
    workingDir = repoRoot
    commandLine("sh", "scripts/build-android.sh")
    inputs.files(
        fileTree(repoRoot) {
            include("**/src/**/*.rs")
            include("**/Cargo.toml")
            include("Cargo.lock")
            exclude("target/**")
            exclude("android/**")
        },
    ).withPathSensitivity(PathSensitivity.RELATIVE)
    outputs.dir(layout.buildDirectory.dir("generated"))
    isIgnoreExitValue = true
    doLast {
        val code = executionResult.get().exitValue
        if (code != 0) {
            throw GradleException(
                "The Android native library is out of date and scripts/build-android.sh did not build it (exit $code, output above). " +
                    "Run it from the repository root: sh scripts/build-android.sh. It needs cargo-ndk (cargo install cargo-ndk --locked) and the Android NDK.",
            )
        }
    }
}

tasks.named("preBuild") { dependsOn(nativeLibrary) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2024.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.5")
    testImplementation("junit:junit:4.13.2")
    implementation("androidx.browser:browser:1.8.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")
    implementation("net.java.dev.jna:jna:5.14.0@aar")
    // Android checks certificates in Java, so the TLS library calls into this at startup.
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
}
