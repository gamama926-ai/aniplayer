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
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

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
    val runId: Long = 0L,
)

data class AsrUiState(
    val cacheKey: String? = null,
    val running: Boolean = false,
    val statusText: String? = null,
    val cues: List<SubtitleCue> = emptyList(),
    val completedKey: String? = null,
    val isError: Boolean = false,
    val runId: Long = 0L,
)

object AsrSessionManager {
    private val _state = MutableStateFlow(AsrUiState())
    val state: StateFlow<AsrUiState> = _state.asStateFlow()

    private val runIdGen = AtomicLong(0L)
    internal val pendingRequest = AtomicReference<AsrRequest?>(null)

    fun start(context: Context, req: AsrRequest) {
        val cur = _state.value
        if (!req.forceRefresh && cur.running && cur.cacheKey == req.cacheKey) {
            return
        }
        val nextId = runIdGen.incrementAndGet()
        val tagged = req.copy(runId = nextId)
        pendingRequest.set(tagged)
        _state.update { prev ->
            AsrUiState(
                cacheKey = tagged.cacheKey,
                running = true,
                statusText = "Запуск Whisper (${tagged.modelName}, ${tagged.langBadge})...",
                cues = if (prev.cacheKey == tagged.cacheKey && !tagged.forceRefresh) prev.cues else emptyList(),
                completedKey = null,
                isError = false,
                runId = nextId,
            )
        }
        val started = runCatching {
            AsrForegroundService.startService(context)
            true
        }.getOrElse { err ->
            android.util.Log.e("AniPlayerASR", "Cannot start AsrForegroundService", err)
            pendingRequest.compareAndSet(tagged, null)
            _state.update { prev ->
                if (prev.runId == nextId) {
                    prev.copy(
                        running = false,
                        statusText = "Не удалось запустить фоновый сервис — откройте приложение на экране",
                        isError = true,
                    )
                } else prev
            }
            false
        }
        if (!started) return
    }

    fun cancel(context: Context) {
        val cancelledId = runIdGen.incrementAndGet()
        pendingRequest.set(null)
        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        AsrForegroundService.cancelService(context)
        _state.update { prev ->
            prev.copy(
                running = false,
                statusText = "Распознавание остановлено",
                isError = false,
                runId = cancelledId,
            )
        }
    }

    internal fun currentRunId(): Long = runIdGen.get()

    internal fun updateIfCurrent(runId: Long, transform: (AsrUiState) -> AsrUiState) {
        _state.update { cur ->
            if (cur.runId == runId) transform(cur) else cur
        }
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
            context.startForegroundService(intent)
        }

        fun cancelService(context: Context) {
            runCatching {
                val intent = Intent(context, AsrForegroundService::class.java)
                context.stopService(intent)
            }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    @Volatile
    private var activeJob: Job? = null
    @Volatile
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val nm = getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "ИИ-субтитры Whisper",
            NotificationManager.IMPORTANCE_LOW,
        )
        nm?.createNotificationChannel(ch)
    }

    private fun acquireWakeLock() {
        runCatching {
            val pm = getSystemService(PowerManager::class.java) ?: return
            val wl = wakeLock ?: pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "AniPlayer:WhisperASR").also {
                it.setReferenceCounted(false)
                wakeLock = it
            }
            if (!wl.isHeld) wl.acquire(30L * 60L * 1000L) // 30 min bounded timeout
        }
    }

    private fun releaseWakeLock() {
        runCatching {
            wakeLock?.let { if (it.isHeld) it.release() }
        }
    }

    private fun buildNotification(title: String, text: String, progressPct: Int = -1): android.app.Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(pi)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        if (progressPct in 0..100) {
            builder.setProgress(100, progressPct, false)
        } else {
            builder.setProgress(100, 0, true)
        }
        return builder.build()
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
            android.util.Log.e("AniPlayerASR", "startForeground failed", err)
            false
        }
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        activeJob?.cancel()
        activeJob = null
        releaseWakeLock()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL) {
            if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
            activeJob?.cancel()
            activeJob = null
            releaseWakeLock()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(startId)
            return START_NOT_STICKY
        }

        val req = AsrSessionManager.pendingRequest.getAndSet(null)
        if (req == null) {
            // If an active job is already running (duplicate start intent), keep it alive
            if (activeJob?.isActive == true) return START_NOT_STICKY
            enterForeground(buildNotification("AniPlayer", "Завершение распознавания..."))
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(startId)
            return START_NOT_STICKY
        }

        if (!enterForeground(buildNotification("AniPlayer · Whisper ${req.modelName}", "Подготовка аудио..."))) {
            AsrSessionManager.updateIfCurrent(req.runId) { cur ->
                cur.copy(running = false, statusText = "Ошибка запуска фонового сервиса", isError = true)
            }
            stopSelf(startId)
            return START_NOT_STICKY
        }

        val prevJob = activeJob
        if (prevJob != null && prevJob.isActive) {
            if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
            prevJob.cancel()
        }

        val nm = getSystemService(NotificationManager::class.java)
        val pctRe = Regex("""(\d{1,3})%""")
        acquireWakeLock()

        val job = scope.launch {
            // Wait for previous job to cleanly exit JNI before starting the new one
            runCatching { prevJob?.join() }
            if (AsrSessionManager.currentRunId() != req.runId) return@launch

            var lastNotifMs = 0L
            val onStatus: (String) -> Unit = { st ->
                if (AsrSessionManager.currentRunId() == req.runId) {
                    AsrSessionManager.updateIfCurrent(req.runId) { cur ->
                        cur.copy(statusText = st, running = true, isError = false)
                    }
                    val now = System.currentTimeMillis()
                    if (now - lastNotifMs >= 700L && AsrSessionManager.currentRunId() == req.runId) {
                        lastNotifMs = now
                        val pct = pctRe.find(st)?.groupValues?.get(1)?.toIntOrNull()?.coerceIn(0, 100) ?: -1
                        nm?.notify(NOTIF_ID, buildNotification("AniPlayer · Whisper ${req.modelName}", st, pct))
                    }
                }
            }
            val onPartial: (List<SubtitleCue>) -> Unit = { partial ->
                if (partial.isNotEmpty() && AsrSessionManager.currentRunId() == req.runId) {
                    AsrSessionManager.updateIfCurrent(req.runId) { cur ->
                        cur.copy(cues = partial)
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
                    AsrSessionManager.updateIfCurrent(req.runId) { cur ->
                        cur.copy(
                            running = false,
                            cues = cues,
                            completedKey = req.cacheKey,
                            statusText = "ИИ Whisper (${req.langBadge}): ${cues.size} реплик",
                            isError = false,
                        )
                    }
                }.onFailure { err ->
                    if (err !is CancellationException) {
                        android.util.Log.e("AniPlayerASR", "Whisper ASR failed", err)
                        val msg = err.message?.takeIf { it.isNotBlank() } ?: err.javaClass.simpleName
                        AsrSessionManager.updateIfCurrent(req.runId) { cur ->
                            cur.copy(running = false, statusText = "Ошибка: $msg", isError = true)
                        }
                    }
                }
            } finally {
                if (AsrSessionManager.currentRunId() == req.runId) {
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
        if (WhisperNative.isLoaded) WhisperNative.nativeCancelActive()
        activeJob?.cancel()
        activeJob = null
        releaseWakeLock()
        scope.cancel()
        super.onDestroy()
    }
}
