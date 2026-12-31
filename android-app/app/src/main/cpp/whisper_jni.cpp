#include <jni.h>
#include <android/log.h>
#include <sys/resource.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <sstream>
#include <string>
#include <vector>
#include "whisper.h"

#define LOG_TAG "AniPlayerWhisper"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

static std::atomic<bool> g_abort_requested{false};

static bool ggml_abort_cb(void* /* user_data */) {
    return g_abort_requested.load(std::memory_order_relaxed);
}

static bool encoder_begin_cb(struct whisper_context* /* ctx */, struct whisper_state* /* state */, void* /* user_data */) {
    return !g_abort_requested.load(std::memory_order_relaxed);
}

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

extern "C" JNIEXPORT void JNICALL
Java_com_aniplayer_android_WhisperNative_nativeCancelActive(
    JNIEnv* /* env */,
    jobject /* thiz */
) {
    g_abort_requested.store(true, std::memory_order_relaxed);
}

extern "C" JNIEXPORT void JNICALL
Java_com_aniplayer_android_WhisperNative_nativeResetCancel(
    JNIEnv* /* env */,
    jobject /* thiz */
) {
    g_abort_requested.store(false, std::memory_order_relaxed);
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
    cparams.use_gpu = false;    // ARM64 NEON + KleidiAI SME2/I8MM + llamafile CPU backend
    cparams.flash_attn = true;  // Avoids 54-108MB/layer 1500x1500 KQ DRAM cache thrashing
    whisper_context* ctx = whisper_init_from_file_with_params(path, cparams);
    LOGI("whisper_init_from_file(%s, flash_attn=1) -> %p", path, ctx);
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
 * Transcribes a single audio chunk (16kHz mono float PCM) and returns UTF-8 SRT bytes.
 * Supports native Silero VAD (if vad_model_path_j is provided), dynamic audio_ctx for short chunks,
 * and cooperative cancellation via g_abort_requested.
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
    jint n_threads,
    jstring vad_model_path_j
) {
    if (ctx_ptr == 0 || pcm_j == nullptr) {
        return to_jbyte_array(env, "");
    }
    if (g_abort_requested.load(std::memory_order_relaxed)) {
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

    const char* vad_c = vad_model_path_j ? env->GetStringUTFChars(vad_model_path_j, nullptr) : nullptr;
    std::string vad_path = vad_c ? std::string(vad_c) : "";
    if (vad_c) env->ReleaseStringUTFChars(vad_model_path_j, vad_c);

    // Boost thread priority so Android EAS schedules Whisper on BIG/MID cores instead of LITTLE cores
    setpriority(PRIO_PROCESS, 0, -8);
    const auto t_start = std::chrono::steady_clock::now();
    const double audio_s = static_cast<double>(pcm.size()) / 16000.0;

    whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.n_threads = n_threads > 0 ? n_threads : 4;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    params.print_special = false;
    params.translate = (translate_to_en == JNI_TRUE);
    params.no_context = true;       // Prevents hallucination loops & saves RAM on ARM
    params.single_segment = false;
    params.greedy.best_of = 1;      // Fastest decoding on mobile ARM64
    params.temperature = 0.0f;
    params.temperature_inc = 0.0f;  // Disable multi-pass temperature fallback on anime BGM/SFX
    params.max_tokens = 0;          // 0 = upstream 220-token cap; avoids 2-4x redundant encoder re-runs!
    params.suppress_blank = true;
    params.suppress_nst = false;    // Saves per-token map lookups during decoding
    params.no_speech_thold = 0.65f; // Skip silence/music/OP hallucinations early
    params.entropy_thold = 2.4f;
    params.logprob_thold = -1.0f;
    params.language = (lang_str.empty() || lang_str == "auto") ? nullptr : lang_str.c_str();
    params.abort_callback = ggml_abort_cb;
    params.abort_callback_user_data = nullptr;
    params.encoder_begin_callback = encoder_begin_cb;
    params.encoder_begin_callback_user_data = nullptr;

    if (!vad_path.empty()) {
        params.vad = true;
        params.vad_model_path = vad_path.c_str();
        params.vad_params = whisper_vad_default_params();
    } else if (audio_s < 26.0) {
        // Shrink encoder context quadratically for short tail chunks (< 26s)
        int ctx_frames = ((static_cast<int>(std::ceil(audio_s * 50.0)) + 64 + 63) & ~63);
        params.audio_ctx = std::min(1500, std::max(128, ctx_frames));
    }

    int rc = whisper_full(ctx, params, pcm.data(), static_cast<int>(pcm.size()));
    const double elapsed_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t_start).count();
    LOGI("whisper_full(%.1fs, threads=%d, vad=%d, audio_ctx=%d, rc=%d) took %.2fs (%.1fx realtime)",
         audio_s, params.n_threads, params.vad ? 1 : 0, params.audio_ctx, rc, elapsed_s,
         elapsed_s > 0.001 ? audio_s / elapsed_s : 0.0);
    if (rc != 0) {
        if (!g_abort_requested.load(std::memory_order_relaxed)) {
            LOGE("whisper_full failed with rc=%d", rc);
        }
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
