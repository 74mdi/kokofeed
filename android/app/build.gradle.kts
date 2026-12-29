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

dependencies {
    implementation(platform("androidx.compose:compose-bom:2024.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.5")
    implementation("androidx.browser:browser:1.8.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")
    implementation("net.java.dev.jna:jna:5.14.0@aar")
    // Android checks certificates in Java, so the TLS library calls into this at startup.
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
}
