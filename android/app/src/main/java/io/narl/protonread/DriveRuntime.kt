package io.narl.protonread

import android.content.Context

internal object DriveRuntime {
    private external fun initTls(context: Context): Boolean
    private var ready = false
    @Synchronized fun start(context: Context) {
        if (ready) return
        System.loadLibrary("read_bridge")
        check(initTls(context.applicationContext)) { "Android certificate verifier unavailable" }
        ready = true
    }
}
