package com.aniplayer.android

import android.util.Log

object WhisperNative {
    val isLoaded: Boolean = try {
        System.loadLibrary("whisper_jni")
        true
    } catch (t: Throwable) {
        Log.e("AniPlayerWhisper", "Failed to load libwhisper_jni.so", t)
        false
    }

    external fun nativeGetPerfCoreCount(): Int
    external fun nativeCancelActive()
    external fun nativeResetCancel()
    external fun nativeInitContext(modelPath: String): Long
    external fun nativeFreeContext(ctxPtr: Long)
    external fun nativeGetLastTimings(ctxPtr: Long): String
    external fun nativeTranscribeChunkBytes(
        ctxPtr: Long,
        samples: FloatArray,
        offsetMs: Long,
        startIndex: Int,
        lang: String,
        translateToEn: Boolean,
        threads: Int,
    ): ByteArray

    fun perfCoreCount(): Int {
        if (!isLoaded) return 4
        return runCatching { nativeGetPerfCoreCount().coerceIn(2, 6) }.getOrDefault(4)
    }

    fun transcribeChunk(
        ctxPtr: Long,
        samples: FloatArray,
        offsetMs: Long,
        startIndex: Int,
        lang: String,
        threads: Int,
        translateToEn: Boolean = false,
    ): String {
        if (!isLoaded) return ""
        val bytes = nativeTranscribeChunkBytes(
            ctxPtr, samples, offsetMs, startIndex, lang, translateToEn, threads
        )
        return if (bytes.isEmpty()) "" else String(bytes, Charsets.UTF_8)
    }
}
