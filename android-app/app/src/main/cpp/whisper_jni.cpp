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

static std::string format_srt_time(int64_t t_centisec) {
    int64_t ms = t_centisec * 10;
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

extern "C" JNIEXPORT jlong JNICALL
Java_com_aniplayer_android_WhisperNative_nativeInitContext(
    JNIEnv* env,
    jobject /* thiz */,
    jstring model_path_j
) {
    const char* path = env->GetStringUTFChars(model_path_j, nullptr);
    if (!path) return 0;

    whisper_context_params cparams = whisper_context_default_params();
    cparams.use_gpu = false; // CPU NEON/FP16 on Android ARM64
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

extern "C" JNIEXPORT jstring JNICALL
Java_com_aniplayer_android_WhisperNative_nativeTranscribePcm(
    JNIEnv* env,
    jobject /* thiz */,
    jlong ctx_ptr,
    jfloatArray pcm_j,
    jstring lang_j,
    jint n_threads
) {
    if (ctx_ptr == 0 || pcm_j == nullptr) {
        return env->NewStringUTF("");
    }
    auto* ctx = reinterpret_cast<whisper_context*>(ctx_ptr);
    jsize len = env->GetArrayLength(pcm_j);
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
    params.translate = false;
    params.no_context = false;
    params.single_segment = false;
    params.language = (lang_str.empty() || lang_str == "auto") ? nullptr : lang_str.c_str();

    int rc = whisper_full(ctx, params, pcm.data(), static_cast<int>(pcm.size()));
    if (rc != 0) {
        LOGE("whisper_full failed with rc=%d", rc);
        return env->NewStringUTF("");
    }

    std::ostringstream srt;
    int n_seg = whisper_full_n_segments(ctx);
    int idx = 1;
    for (int i = 0; i < n_seg; ++i) {
        const char* txt = whisper_full_get_segment_text(ctx, i);
        if (!txt || std::strlen(txt) == 0) continue;
        int64_t t0 = whisper_full_get_segment_t0(ctx, i);
        int64_t t1 = whisper_full_get_segment_t1(ctx, i);
        srt << idx++ << "\n"
            << format_srt_time(t0) << " --> " << format_srt_time(t1) << "\n"
            << txt << "\n\n";
    }
    return env->NewStringUTF(srt.str().c_str());
}
