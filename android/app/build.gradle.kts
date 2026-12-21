plugins {
    id("com.android.application") version "8.13.2"
    id("org.jetbrains.kotlin.android") version "2.2.21"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.21"
}

android {
    namespace = "io.narl.protonread"
    compileSdk = 36
    ndkVersion = "30.0.16248370"
    buildToolsVersion = "37.0.0"
    defaultConfig {
        applicationId = "io.narl.protonread"
        minSdk = 30
        targetSdk = 36
        versionCode = 6
        versionName = "0.2.3"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    buildFeatures { compose = true }
    testOptions.unitTests.isIncludeAndroidResources = true
    sourceSets["main"].apply {
        java.srcDir("build/generated/bridge")
        jniLibs.srcDir("build/generated/jni")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
kotlin { jvmToolchain(17) }
dependencies {
    implementation("androidx.core:core-ktx:1.17.0")
    implementation("androidx.tracing:tracing:1.2.0")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation("net.java.dev.jna:jna:5.17.0") { artifact { type = "aar" } }
    implementation(platform("androidx.compose:compose-bom:2026.06.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.animation:animation")
}

val testAndroidRuntime by configurations.creating { isTransitive = false }
dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.16")
    testImplementation("androidx.test:core:1.7.0")
    testImplementation("androidx.test:runner:1.7.0")
    testImplementation(platform("androidx.compose:compose-bom:2026.06.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    testAndroidRuntime("org.robolectric:android-all-instrumented:14-robolectric-10818077-i7")
}
tasks.withType<Test>().configureEach {
    systemProperty("robolectric.offline", "true")
    doFirst {
        systemProperty("robolectric.dependency.dir", testAndroidRuntime.singleFile.parent)
    }
}
