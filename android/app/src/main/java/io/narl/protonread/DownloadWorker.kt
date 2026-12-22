package io.narl.protonread

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.core.app.NotificationCompat
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import java.util.concurrent.TimeUnit

/**
 * Works through the download queue. Rust owns the queue, the transfer and
 * resuming; WorkManager decides when a network fits and keeps the process
 * alive. Progress is read from the queue, never stored twice.
 */
internal class DownloadWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    private val notifications = context.getSystemService(NotificationManager::class.java)

    override suspend fun getForegroundInfo() = info("Saving for offline reading", null)

    override suspend fun doWork(): Result = coroutineScope {
        val drive = DriveRuntime.drive(applicationContext)
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL, "Offline downloads", NotificationManager.IMPORTANCE_LOW))
        // Refused when the app is in the background; the work itself may still run.
        runCatching { setForeground(getForegroundInfo()) }
        val work = async(Dispatchers.IO) { while (!isStopped && drive.downloadNext()) Unit }
        try {
            while (!work.isCompleted) {
                val rows = drive.downloads()
                rows.firstOrNull { it.state == "running" }?.let { row ->
                    val percent = if (row.size > 0u) (row.done * 100u / row.size).toInt() else null
                    val left = rows.count { it.state == "queued" }
                    runCatching {
                        notifications.notify(NOTIFICATION, info(
                            "${row.name} · ${row.label}", percent,
                            if (left > 0) "$left more waiting" else null,
                        ).notification)
                    }
                }
                delay(800)
            }
            work.await()
        } catch (e: CancellationException) {
            // The network went away, or the reader paused: leave it resumable.
            drive.stopDownloads()
            throw e
        }
        val failed = drive.downloads().filter { it.state == "failed" }
        if (failed.isNotEmpty() && !online() && runAttemptCount < 5) {
            failed.groupBy { it.series }.forEach { (series, rows) -> drive.save(series, rows.map { it.release }) }
            Result.retry()
        } else Result.success()
    }

    private fun online(): Boolean {
        val manager = applicationContext.getSystemService(ConnectivityManager::class.java)
        return manager.getNetworkCapabilities(manager.activeNetwork)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
    }

    private fun info(title: String, percent: Int?, detail: String? = null): ForegroundInfo {
        val open = PendingIntent.getActivity(applicationContext, 0,
            Intent(applicationContext, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val notification = NotificationCompat.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(title)
            .setContentText(listOfNotNull(percent?.let { "$it %" }, detail).joinToString(" · "))
            .setProgress(100, percent ?: 0, percent == null)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(open)
            .build()
        return ForegroundInfo(NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }

    companion object {
        private const val CHANNEL = "offline"
        private const val NOTIFICATION = 1
        private const val WORK = "offline"

        /** Start on what is queued, or restart with another network rule. */
        fun start(context: Context, wifiOnly: Boolean) {
            val request = OneTimeWorkRequestBuilder<DownloadWorker>()
                .setConstraints(Constraints(if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED))
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(WORK, ExistingWorkPolicy.REPLACE, request)
        }
    }
}
