package com.aniplayer.android

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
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
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun cancel(context: Context) {
            runCatching {
                val intent = Intent(context, ModelDownloadService::class.java).apply {
                    action = ACTION_CANCEL
                }
                context.startService(intent)
            }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var activeJob: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            val ch = NotificationChannel(
                CHANNEL_ID,
                "Загрузка моделей Whisper",
                NotificationManager.IMPORTANCE_LOW,
            )
            nm?.createNotificationChannel(ch)
        }
    }

    private fun buildNotification(title: String, text: String, progressPct: Int): android.app.Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setProgress(100, progressPct.coerceIn(0, 100), progressPct <= 0)
            .build()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL) {
            activeJob?.cancel()
            WhisperModelManager.markCancelled()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        val modelId = intent?.getStringExtra(EXTRA_MODEL_ID)
        val spec = modelId?.let { id -> WhisperModelManager.MODELS.find { it.id == id } }
        if (spec == null) {
            val emptyNotif = buildNotification("AniPlayer", "Завершение загрузки...", 0)
            runCatching {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    startForeground(NOTIF_ID, emptyNotif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
                } else {
                    startForeground(NOTIF_ID, emptyNotif)
                }
            }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        val initialNotif = buildNotification("AniPlayer", "Загрузка модели ${spec.name}...", 0)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, initialNotif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(NOTIF_ID, initialNotif)
        }

        val nm = getSystemService(NotificationManager::class.java)
        activeJob?.cancel()
        lateinit var currentJob: Job
        currentJob = scope.launch {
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
            } finally {
                if (activeJob == currentJob) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf(startId)
                }
            }
        }
        activeJob = currentJob

        return START_NOT_STICKY
    }

    override fun onDestroy() {
        activeJob?.cancel()
        WhisperModelManager.markCancelled()
        scope.cancel()
        super.onDestroy()
    }
}
