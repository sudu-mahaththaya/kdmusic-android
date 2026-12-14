plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "com.kdmusic.ytmusic"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.kdmusic.ytmusic"
        minSdk = 26
        targetSdk = 35
        versionCode = 10
        versionName = "0.6.1"
        // libkdcore.so is built by cargo (see ../build-apk.sh) into jniLibs.
        // ABI selection lives in `splits` below (per-ABI APKs).
        packaging {
            jniLibs { useLegacyPackaging = true }
        }
    }

    signingConfigs {
        // Same debug key as the old hand-built APKs (dist/keys) so updates
        // install over them without uninstalling (keeps downloads).
        create("kddebug") {
            storeFile = file("../../dist/keys/debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }
    buildTypes {
        debug { signingConfig = signingConfigs.getByName("kddebug") }
        release {
            signingConfig = signingConfigs.getByName("kddebug")
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    // Per-ABI release APKs: phones download only their own libkdcore.so
    // (~4 MB saved vs the universal bundle). build-apk.sh copies the
    // arm64 build to the historic dist/kdmusic-android.apk name.
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = false
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    buildFeatures { compose = true }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(composeBom)
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended:1.7.5")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.6")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    // UniFFI Kotlin bindings load libkdcore.so through JNA.
    implementation("net.java.dev.jna:jna:5.14.0@aar")
}
