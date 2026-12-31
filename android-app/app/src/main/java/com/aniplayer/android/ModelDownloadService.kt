package com.aniplayer.android

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

class ModelDownloadService : Service() {
    companion object {
        const val CHANNEL_ID = "aniplayer_model_dl"
        const val NOTIF_ID = 4077
        const val EXTRA_MODEL_ID = "model_id"
        const val ACTION_CANCEL = "com.aniplayer.android.CANCEL_MODEL_DL"

        fun start(context: Context, modelId: String) {
            val intent = Intent(context, ModelDownloadService::class.java).apply {
                putExtra(EXTRA_MODEL_ID, modelId)
            }
            context.startForegroundService(intent)
        }

        fun cancel(context: Context) {
            runCatching {
                val intent = Intent(context, ModelDownloadService::class.java)
                context.stopService(intent)
            }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    @Volatile
    private var activeJob: Job? = null
    @Volatile
    private var completedNormally: Boolean = false
    @Volatile
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val nm = getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "Загрузка моделей Whisper",
            NotificationManager.IMPORTANCE_LOW,
        )
        nm?.createNotificationChannel(ch)
    }

    private fun acquireWakeLock() {
        runCatching {
            val pm = getSystemService(PowerManager::class.java) ?: return
            val wl = wakeLock ?: pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "AniPlayer:ModelDownload").also {
                it.setReferenceCounted(false)
                wakeLock = it
            }
            if (!wl.isHeld) wl.acquire(20L * 60L * 1000L)
        }
    }

    private fun releaseWakeLock() {
        runCatching {
            wakeLock?.let { if (it.isHeld) it.release() }
        }
    }

    private fun buildNotification(title: String, text: String, progressPct: Int): android.app.Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            this,
            1,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(pi)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setProgress(100, progressPct.coerceIn(0, 100), progressPct <= 0)
            .build()
    }

    private fun enterForeground(notif: android.app.Notification): Boolean {
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(NOTIF_ID, notif)
            }
            true
        }.getOrElse { err ->
            android.util.Log.e("AniPlayerModelDL", "startForeground failed", err)
            false
        }
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        activeJob?.cancel()
        activeJob = null
        releaseWakeLock()
        WhisperModelManager.markCancelled()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL) {
            activeJob?.cancel()
            activeJob = null
            releaseWakeLock()
            WhisperModelManager.markCancelled()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(startId)
            return START_NOT_STICKY
        }

        val modelId = intent?.getStringExtra(EXTRA_MODEL_ID)
        val spec = modelId?.let { id -> WhisperModelManager.MODELS.find { it.id == id } }
        if (spec == null) {
            enterForeground(buildNotification("AniPlayer", "Завершение загрузки...", 0))
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(startId)
            return START_NOT_STICKY
        }

        if (!enterForeground(buildNotification("AniPlayer", "Загрузка модели ${spec.name}...", 0))) {
            WhisperModelManager.markCancelled()
            stopSelf(startId)
            return START_NOT_STICKY
        }

        val nm = getSystemService(NotificationManager::class.java)
        val prevJob = activeJob
        prevJob?.cancel()
        completedNormally = false
        acquireWakeLock()

        val job = scope.launch {
            runCatching { prevJob?.join() }
            var lastNotifPct = -1
            try {
                WhisperModelManager.runResumableDownload(applicationContext, spec) { pct ->
                    val pInt = (pct * 100f).toInt().coerceIn(0, 100)
                    if (pInt != lastNotifPct && (pInt - lastNotifPct >= 2 || pInt == 100)) {
                        lastNotifPct = pInt
                        nm?.notify(
                            NOTIF_ID,
                            buildNotification("AniPlayer · Whisper ${spec.name}", "Загружено $pInt%", pInt),
                        )
                    }
                }
                completedNormally = true
            } finally {
                if (activeJob === coroutineContext[Job]) {
                    activeJob = null
                    releaseWakeLock()
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf(startId)
                }
            }
        }
        activeJob = job
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        val wasActive = activeJob?.isActive == true
        activeJob?.cancel()
        activeJob = null
        releaseWakeLock()
        // Only mark cancelled if interrupted before completion (never clobber success/error states!)
        if (wasActive && !completedNormally) {
            WhisperModelManager.markCancelled()
        }
        scope.cancel()
        super.onDestroy()
    }
}
