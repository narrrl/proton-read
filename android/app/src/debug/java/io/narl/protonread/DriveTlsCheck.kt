package io.narl.protonread

import android.app.Activity
import android.app.Instrumentation
import android.os.Bundle
import java.net.URL
import java.security.KeyStore
import java.security.cert.*
import javax.net.ssl.HttpsURLConnection

/** Explicit adb smoke test for the native TLS stack. Does not open the library or vault. */
class DriveTlsCheck : Instrumentation() {
    private external fun probe(): String

    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        start()
    }

    // Reproduce the extra pass performed by the 0.1.1 Android companion,
    // separately from the actual Rust request. Only report a fixed category.
    private fun compareLegacyCheck(): String {
        val connection = URL("https://drive-api.proton.me/").openConnection() as HttpsURLConnection
        connection.connectTimeout = 10000
        connection.readTimeout = 10000
        connection.instanceFollowRedirects = false
        connection.requestMethod = "HEAD"
        return try {
            connection.connect()
            val path = CertificateFactory.getInstance("X.509").generateCertPath(connection.serverCertificates.toList())
            val validator = CertPathValidator.getInstance("PKIX")
            val checker = validator.revocationChecker as PKIXRevocationChecker
            checker.options = setOf(PKIXRevocationChecker.Option.SOFT_FAIL, PKIXRevocationChecker.Option.ONLY_END_ENTITY)
            val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
            val params = PKIXBuilderParameters(store, null)
            params.addCertPathChecker(checker)
            params.isRevocationEnabled = false
            validator.validate(path, params)
            "passed"
        } catch (e: CertPathValidatorException) {
            when {
                e.reason == CertPathValidatorException.BasicReason.REVOKED -> "revoked"
                e.message?.contains("responder", ignoreCase = true) == true -> "OCSP responder unavailable"
                else -> e.reason.toString()
            }
        } catch (e: Exception) {
            e.javaClass.simpleName
        } finally {
            connection.disconnect()
        }
    }

    override fun onStart() {
        DriveRuntime.start(targetContext)
        val legacy = compareLegacyCheck()
        val result = probe()
        finish(if (result.startsWith("TLS OK")) Activity.RESULT_OK else Activity.RESULT_CANCELED,
            Bundle().apply { putString("drive_tls", result); putString("legacy_check", legacy) })
    }
}
