package io.narl.protonread

import android.app.Activity
import android.app.Instrumentation
import android.os.Bundle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import uniffi.read_bridge.Drive
import java.io.File

/** Explicit debug-only smoke test. Never log names, IDs, secrets or SDK errors. */
class DriveBrowseCheck : Instrumentation() {
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        start()
    }

    override fun onStart() {
        val result = try {
            runBlocking(Dispatchers.IO) {
                val app = targetContext.applicationContext
                DriveRuntime.start(app)
                Drive(File(app.noBackupFilesDir, "catalogs.sqlite3").path, KeystoreSecretStore(app)).use { drive ->
                    when {
                        drive.username().isEmpty() -> "signed out"
                        drive.folders("").none { it.kind == "Drive" } -> "missing root"
                        drive.folders("").none { it.kind == "Devices" } -> "no devices"
                        else -> "roots and devices loaded"
                    }
                }
            }
        } catch (_: Exception) {
            "browse error"
        }
        finish(if (result == "roots and devices loaded") Activity.RESULT_OK else Activity.RESULT_CANCELED,
            Bundle().apply { putString("drive_browse", result) })
    }
}
