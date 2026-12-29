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

    external fun nativeInitContext(modelPath: String): Long
    external fun nativeFreeContext(ctxPtr: Long)
    external fun nativeTranscribePcm(
        ctxPtr: Long,
        samples: FloatArray,
        lang: String,
        threads: Int,
    ): String
}
