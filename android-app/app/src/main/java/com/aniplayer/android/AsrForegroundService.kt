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
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class AsrRequest(
    val cacheKey: String,
    val modelName: String,
    val langBadge: String,
    val offlineFilePath: String?,
    val hlsUrl: String,
    val referer: String?,
    val preferAudioLang: String,
    val expectedLang: String,
    val translateToEn: Boolean,
    val forceRefresh: Boolean,
)

data class AsrUiState(
    val cacheKey: String? = null,
    val running: Boolean = false,
    val statusText: String? = null,
    val cues: List<SubtitleCue> = emptyList(),
    val completedKey: String? = null,
    val isError: Boolean = false,
)

object AsrSessionManager {
    private val _state = MutableStateFlow(AsrUiState())
    val state: StateFlow<AsrUiState> = _state.asStateFlow()

    @Volatile
    internal var pendingRequest: AsrRequest? = null

    fun start(context: Context, req: AsrRequest) {
        val cur = _state.value
        if (!req.forceRefresh && cur.running && cur.cacheKey == req.cacheKey) {
            return
        }
        pendingRequest = req
        _state.value = AsrUiState(
            cacheKey = req.cacheKey,
            running = true,
            statusText = "Запуск Whisper (${req.modelName}, ${req.langBadge})...",
            cues = if (cur.cacheKey == req.cacheKey && !req.forceRefresh) cur.cues else emptyList(),
            completedKey = null,
            isError = false,
        )
        AsrForegroundService.startService(context)
    }

    fun cancel(context: Context) {
        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        AsrForegroundService.cancelService(context)
        val cur = _state.value
        _state.value = cur.copy(
            running = false,
            statusText = "Распознавание остановлено",
            isError = false,
        )
    }

    internal fun updateState(transform: (AsrUiState) -> AsrUiState) {
        _state.value = transform(_state.value)
    }
}

class AsrForegroundService : Service() {
    companion object {
        const val CHANNEL_ID = "aniplayer_whisper_asr"
        const val NOTIF_ID = 4078
        const val ACTION_START = "com.aniplayer.android.START_ASR"
        const val ACTION_CANCEL = "com.aniplayer.android.CANCEL_ASR"

        fun startService(context: Context) {
            val intent = Intent(context, AsrForegroundService::class.java).apply {
                action = ACTION_START
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun cancelService(context: Context) {
            runCatching {
                val intent = Intent(context, AsrForegroundService::class.java).apply {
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
                "ИИ-субтитры Whisper",
                NotificationManager.IMPORTANCE_LOW,
            )
            nm?.createNotificationChannel(ch)
        }
    }

    private fun buildNotification(title: String, text: String, progressPct: Int = -1): android.app.Notification {
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
        if (progressPct in 0..100) {
            builder.setProgress(100, progressPct, false)
        } else {
            builder.setProgress(100, 0, true)
        }
        return builder.build()
    }

    private fun enterForeground(notif: android.app.Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(NOTIF_ID, notif)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL) {
            if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
            activeJob?.cancel()
            activeJob = null
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        val req = AsrSessionManager.pendingRequest
        if (req == null) {
            runCatching { enterForeground(buildNotification("AniPlayer", "Завершение распознавания...")) }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        enterForeground(buildNotification("AniPlayer · Whisper ${req.modelName}", "Подготовка аудио..."))

        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        activeJob?.cancel()

        val nm = getSystemService(NotificationManager::class.java)
        val pctRe = Regex("""(\d{1,3})%""")
        lateinit var currentJob: Job
        currentJob = scope.launch {
            var lastNotifMs = 0L
            val onStatus: (String) -> Unit = { st ->
                AsrSessionManager.updateState { cur ->
                    if (cur.cacheKey == req.cacheKey) cur.copy(statusText = st, running = true, isError = false) else cur
                }
                val now = System.currentTimeMillis()
                if (now - lastNotifMs >= 700L) {
                    lastNotifMs = now
                    val pct = pctRe.find(st)?.groupValues?.get(1)?.toIntOrNull()?.coerceIn(0, 100) ?: -1
                    nm?.notify(NOTIF_ID, buildNotification("AniPlayer · Whisper ${req.modelName}", st, pct))
                }
            }
            val onPartial: (List<SubtitleCue>) -> Unit = { partial ->
                if (partial.isNotEmpty()) {
                    AsrSessionManager.updateState { cur ->
                        if (cur.cacheKey == req.cacheKey) cur.copy(cues = partial) else cur
                    }
                }
            }

            try {
                val res = if (req.offlineFilePath != null) {
                    WhisperModelManager.transcribeLocalFile(
                        context = applicationContext,
                        mediaFilePath = req.offlineFilePath,
                        langOverride = req.expectedLang,
                        translateToEn = req.translateToEn,
                        onStatus = onStatus,
                        onPartialSrt = { srt -> onPartial(AnimeApi.parseSrtOrVtt(srt)) },
                    ).map { srt ->
                        HlsMediaHelper.saveCachedAsr(applicationContext, req.cacheKey, srt)
                        AnimeApi.parseSrtOrVtt(srt)
                    }
                } else {
                    HlsMediaHelper.transcribeHlsEpisode(
                        context = applicationContext,
                        hlsUrl = req.hlsUrl,
                        referer = req.referer,
                        preferAudioLang = req.preferAudioLang,
                        langOverride = req.expectedLang,
                        translateToEn = req.translateToEn,
                        cacheKey = req.cacheKey,
                        forceRefresh = req.forceRefresh,
                        onPartialCues = onPartial,
                        onStatus = onStatus,
                    )
                }

                res.onSuccess { cues ->
                    AsrSessionManager.updateState { cur ->
                        if (cur.cacheKey == req.cacheKey) {
                            cur.copy(
                                running = false,
                                cues = cues,
                                completedKey = req.cacheKey,
                                statusText = "ИИ Whisper (${req.langBadge}): ${cues.size} реплик",
                                isError = false,
                            )
                        } else cur
                    }
                }.onFailure { err ->
                    if (err !is CancellationException) {
                        android.util.Log.e("AniPlayerASR", "Whisper ASR failed", err)
                        val msg = err.message?.takeIf { it.isNotBlank() } ?: err.javaClass.simpleName
                        AsrSessionManager.updateState { cur ->
                            if (cur.cacheKey == req.cacheKey) {
                                cur.copy(running = false, statusText = "Ошибка: $msg", isError = true)
                            } else cur
                        }
                    }
                }
            } finally {
                if (activeJob === currentJob) {
                    activeJob = null
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
            }
        }
        activeJob = currentJob
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        scope.cancel()
        super.onDestroy()
    }
}
