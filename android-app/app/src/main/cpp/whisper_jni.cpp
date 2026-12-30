#include <jni.h>
#include <android/log.h>
#include <cstdio>
#include <cstring>
#include <sstream>
#include <string>
#include <vector>
#include "whisper.h"

#define LOG_TAG "AniPlayerWhisper"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

static std::string format_srt_time_ms(int64_t ms) {
    if (ms < 0) ms = 0;
    int64_t hrs = ms / 3600000;
    ms %= 3600000;
    int64_t mins = ms / 60000;
    ms %= 60000;
    int64_t secs = ms / 1000;
    ms %= 1000;
    char buf[32];
    std::snprintf(buf, sizeof(buf), "%02lld:%02lld:%02lld,%03lld",
                  static_cast<long long>(hrs),
                  static_cast<long long>(mins),
                  static_cast<long long>(secs),
                  static_cast<long long>(ms));
    return std::string(buf);
}

static jbyteArray to_jbyte_array(JNIEnv* env, const std::string& s) {
    const jsize len = static_cast<jsize>(s.size());
    jbyteArray arr = env->NewByteArray(len);
    if (arr != nullptr && len > 0) {
        env->SetByteArrayRegion(arr, 0, len, reinterpret_cast<const jbyte*>(s.data()));
    }
    return arr;
}

extern "C" JNIEXPORT jlong JNICALL
Java_com_aniplayer_android_WhisperNative_nativeInitContext(
    JNIEnv* env,
    jobject /* thiz */,
    jstring model_path_j
) {
    if (!model_path_j) return 0;
    const char* path = env->GetStringUTFChars(model_path_j, nullptr);
    if (!path) return 0;

    whisper_context_params cparams = whisper_context_default_params();
    cparams.use_gpu = false;     // ARM64 NEON CPU backend
    cparams.flash_attn = true;   // Lower RAM usage & faster attention on ARM64
    whisper_context* ctx = whisper_init_from_file_with_params(path, cparams);
    LOGI("whisper_init_from_file(%s) -> %p", path, ctx);
    env->ReleaseStringUTFChars(model_path_j, path);
    return reinterpret_cast<jlong>(ctx);
}

extern "C" JNIEXPORT void JNICALL
Java_com_aniplayer_android_WhisperNative_nativeFreeContext(
    JNIEnv* /* env */,
    jobject /* thiz */,
    jlong ctx_ptr
) {
    if (ctx_ptr != 0) {
        whisper_free(reinterpret_cast<whisper_context*>(ctx_ptr));
    }
}

/**
 * Transcribes a single audio chunk (e.g. 60s of 16kHz mono float PCM) and returns UTF-8 SRT bytes.
 * Returning jbyteArray instead of jstring avoids ART CheckJNI SIGABRT on invalid Modified UTF-8.
 */
extern "C" JNIEXPORT jbyteArray JNICALL
Java_com_aniplayer_android_WhisperNative_nativeTranscribeChunkBytes(
    JNIEnv* env,
    jobject /* thiz */,
    jlong ctx_ptr,
    jfloatArray pcm_j,
    jlong offset_ms,
    jint start_index,
    jstring lang_j,
    jboolean translate_to_en,
    jint n_threads
) {
    if (ctx_ptr == 0 || pcm_j == nullptr) {
        return to_jbyte_array(env, "");
    }
    auto* ctx = reinterpret_cast<whisper_context*>(ctx_ptr);
    jsize len = env->GetArrayLength(pcm_j);
    if (len <= 0) {
        return to_jbyte_array(env, "");
    }

    std::vector<float> pcm(static_cast<size_t>(len));
    env->GetFloatArrayRegion(pcm_j, 0, len, pcm.data());

    const char* lang_c = lang_j ? env->GetStringUTFChars(lang_j, nullptr) : nullptr;
    std::string lang_str = lang_c ? std::string(lang_c) : "auto";
    if (lang_c) env->ReleaseStringUTFChars(lang_j, lang_c);

    whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.n_threads = n_threads > 0 ? n_threads : 4;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    params.print_special = false;
    params.translate = (translate_to_en == JNI_TRUE);
    params.no_context = true;      // Prevents hallucination loops & saves RAM on ARM
    params.single_segment = false;
    params.greedy.best_of = 1;     // Fastest decoding on mobile ARM64
    params.temperature = 0.0f;
    params.temperature_inc = 0.0f; // Disable multi-pass temperature fallback on anime BGM/SFX
    params.suppress_blank = true;
    params.suppress_nst = true;
    params.no_speech_thold = 0.6f; // Skip silence/music/OP hallucinations
    params.entropy_thold = 2.4f;
    params.language = (lang_str.empty() || lang_str == "auto") ? nullptr : lang_str.c_str();

    int rc = whisper_full(ctx, params, pcm.data(), static_cast<int>(pcm.size()));
    if (rc != 0) {
        LOGE("whisper_full failed with rc=%d", rc);
        return to_jbyte_array(env, "");
    }

    std::ostringstream srt;
    int n_seg = whisper_full_n_segments(ctx);
    int idx = start_index > 0 ? start_index : 1;
    for (int i = 0; i < n_seg; ++i) {
        const char* txt = whisper_full_get_segment_text(ctx, i);
        if (!txt) continue;
        while (*txt == ' ' || *txt == '\t' || *txt == '\r' || *txt == '\n') ++txt;
        if (*txt == '\0') continue;
        int64_t t0_ms = whisper_full_get_segment_t0(ctx, i) * 10 + offset_ms;
        int64_t t1_ms = whisper_full_get_segment_t1(ctx, i) * 10 + offset_ms;
        if (t1_ms <= t0_ms) t1_ms = t0_ms + 500;
        srt << idx++ << "\n"
            << format_srt_time_ms(t0_ms) << " --> " << format_srt_time_ms(t1_ms) << "\n"
            << txt << "\n\n";
    }
    return to_jbyte_array(env, srt.str());
}
