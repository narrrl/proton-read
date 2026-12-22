package io.narl.protonread

import android.content.Context
import uniffi.read_bridge.Drive
import java.io.File

/**
 * The one [Drive] of the process. The screens and the download worker share
 * it: a second one would have its own session, caches and database locks.
 */
internal object DriveRuntime {
    private external fun initTls(context: Context): Boolean
    private var ready = false
    private var drive: Drive? = null

    @Synchronized fun start(context: Context) {
        if (ready) return
        System.loadLibrary("read_bridge")
        check(initTls(context.applicationContext)) { "Android certificate verifier unavailable" }
        ready = true
    }

    @Synchronized fun drive(context: Context): Drive = drive ?: run {
        val app = context.applicationContext
        start(app)
        Drive(File(app.noBackupFilesDir, "catalogs.sqlite3").path, KeystoreSecretStore(app), PdfDocuments)
            .also { drive = it }
    }
}
