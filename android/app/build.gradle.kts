plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "app.darkhub"
    compileSdk = 34
    buildToolsVersion = "34.0.0"

    defaultConfig {
        applicationId = "app.darkhub"
        minSdk = 26
        targetSdk = 34
        versionCode = 28
        versionName = "3.5.1"
    }

    // One APK per processor: phones get only the arm64 engine (half the download); x86_64 is for emulators.
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    // The same key on this computer and on GitHub, so a downloaded build updates an installed one.
    // android/darkhub.keystore isn't in git; GitHub writes it from a secret.
    val keyFile = rootProject.file(System.getenv("DARKHUB_KEYSTORE") ?: "darkhub.keystore")
    signingConfigs {
        create("darkhub") {
            storeFile = keyFile
            storePassword = System.getenv("DARKHUB_KEYSTORE_PASSWORD") ?: "android"
            keyAlias = System.getenv("DARKHUB_KEY_ALIAS") ?: "androiddebugkey"
            keyPassword = System.getenv("DARKHUB_KEY_PASSWORD") ?: "android"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // A test build for installing by hand, not a store release.
            signingConfig = signingConfigs.getByName(if (keyFile.exists()) "darkhub" else "debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    sourceSets["main"].assets.srcDirs("src/main/assets", layout.buildDirectory.dir("shared-assets"))
    packaging { jniLibs { useLegacyPackaging = true } }
}

dependencies {
    // Newer browser-engine settings: the computer's device hints for Teams and other "computer mode" sites.
    implementation("androidx.webkit:webkit:1.12.1")
    // Hands single files to other apps safely (FileProvider).
    implementation("androidx.core:core:1.13.1")
}

// The chat page is the desktop app's own (src/native.html), so both look and work alike.
val copySharedAssets by tasks.registering(Copy::class) {
    from("../../src/native.html")
    into(layout.buildDirectory.dir("shared-assets"))
}
tasks.named("preBuild") { dependsOn(copySharedAssets) }
