package com.aniplayer.android

object WhisperNative {
    @Volatile
    var isLoaded: Boolean = false
        private set

    init {
        isLoaded = runCatching {
            System.loadLibrary("whisper_jni")
            true
        }.getOrDefault(false)
    }

    external fun nativeCancelActive()
    external fun nativeResetCancel()
    external fun nativeInitContext(modelPath: String): Long
    external fun nativeFreeContext(ctxPtr: Long)
    external fun nativeTranscribeChunkBytes(
        ctxPtr: Long,
        samples: FloatArray,
        offsetMs: Long,
        startIndex: Int,
        lang: String,
        translateToEn: Boolean,
        threads: Int,
    ): ByteArray

    fun transcribeChunk(
        ctxPtr: Long,
        samples: FloatArray,
        offsetMs: Long,
        startIndex: Int,
        lang: String,
        translateToEn: Boolean = false,
        threads: Int,
    ): String {
        val bytes = nativeTranscribeChunkBytes(
            ctxPtr, samples, offsetMs, startIndex, lang, translateToEn, threads
        )
        return if (bytes.isEmpty()) "" else String(bytes, Charsets.UTF_8)
    }
}
