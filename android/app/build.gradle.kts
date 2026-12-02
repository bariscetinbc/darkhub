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
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Signed with the debug key for now: an installable test build, not a store release.
            signingConfig = signingConfigs.getByName("debug")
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

// The chat page is the desktop app's own (src/native.html), so both look and work alike.
val copySharedAssets by tasks.registering(Copy::class) {
    from("../../src/native.html")
    into(layout.buildDirectory.dir("shared-assets"))
}
tasks.named("preBuild") { dependsOn(copySharedAssets) }
