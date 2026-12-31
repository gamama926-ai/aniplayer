#include <jni.h>
#include <android/log.h>
#include <sched.h>
#include <unistd.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <mutex>
#include <sstream>
#include <string>
#include <vector>
#include "whisper.h"

#define LOG_TAG "AniPlayerWhisper"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, LOG_TAG, __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, LOG_TAG, __VA_ARGS__)

static std::atomic<bool> g_abort_requested{false};
static std::atomic<int> g_last_enc_calls{0};
static std::mutex g_perf_mask_mu;
static bool g_perf_mask_inited = false;
static cpu_set_t g_perf_cpu_mask;
static int g_perf_cpu_count = 4;

/**
 * Detects BIG + MID performance cores by reading /sys/devices/system/cpu/cpuN/cpufreq/cpuinfo_max_freq.
 * Pinning the parent thread to BIG+MID cores before whisper_full() ensures all child pthreads
 * spawned by ggml-cpu inherit the BIG+MID mask and are NEVER stranded on slow LITTLE cores by Android EAS!
 */
static void init_perf_cpu_mask_locked() {
    if (g_perf_mask_inited) return;
    g_perf_mask_inited = true;
    CPU_ZERO(&g_perf_cpu_mask);

    long n_cpus = sysconf(_SC_NPROCESSORS_CONF);
    if (n_cpus <= 0 || n_cpus > 64) n_cpus = 8;

    std::vector<std::pair<int, long>> freqs;
    freqs.reserve(static_cast<size_t>(n_cpus));
    long min_f = LONG_MAX;
    long max_f = 0;

    for (int i = 0; i < static_cast<int>(n_cpus); ++i) {
        char p[96];
        std::snprintf(p, sizeof(p), "/sys/devices/system/cpu/cpu%d/cpufreq/cpuinfo_max_freq", i);
        std::ifstream f(p);
        long khz = 0;
        if (f >> khz && khz > 0) {
            freqs.emplace_back(i, khz);
            if (khz < min_f) min_f = khz;
            if (khz > max_f) max_f = khz;
        }
    }

    int count = 0;
    if (!freqs.empty() && max_f > min_f) {
        // Select all cores strictly faster than the slowest LITTLE cluster
        for (const auto& [cpu, khz] : freqs) {
            if (khz > min_f && cpu < CPU_SETSIZE) {
                CPU_SET(cpu, &g_perf_cpu_mask);
                ++count;
            }
        }
    }
    if (count < 2) {
        // Homogeneous SoC or sysfs unreadable: use all available cores (clamped 2..6)
        CPU_ZERO(&g_perf_cpu_mask);
        int fallback = std::max(2, std::min(6, static_cast<int>(n_cpus)));
        for (int i = 0; i < static_cast<int>(n_cpus) && i < CPU_SETSIZE; ++i) {
            CPU_SET(i, &g_perf_cpu_mask);
        }
        g_perf_cpu_count = fallback;
    } else {
        // Leave 1 BIG/MID core free when >=5 perf cores exist so ExoPlayer/UI/AudioFlinger never preempt ggml_barrier!
        int optimal = (count >= 5) ? (count - 1) : count;
        g_perf_cpu_count = std::max(2, std::min(4, optimal));
    }
    LOGI("Detected %d BIG/MID performance cores out of %ld total (min=%ldkHz max=%ldkHz)",
         g_perf_cpu_count, n_cpus, min_f == LONG_MAX ? 0L : min_f, max_f);
}

struct ChunkRunState {
    int encoder_calls = 0;
    int max_encoder_calls = 2;
};

static bool ggml_abort_cb(void* /* user_data */) {
    return g_abort_requested.load(std::memory_order_relaxed);
}

static bool encoder_begin_cb(struct whisper_context* /* ctx */, struct whisper_state* /* state */, void* user_data) {
    if (g_abort_requested.load(std::memory_order_relaxed)) return false;
    auto* st = static_cast<ChunkRunState*>(user_data);
    if (st != nullptr) {
        if (st->encoder_calls >= st->max_encoder_calls) {
            // Prevent BGM/OP timestamp hallucination loops from re-encoding the same 30s chunk 10-30x!
            return false;
        }
        st->encoder_calls++;
    }
    return true;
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

static std::string sanitize_srt_text(const char* raw) {
    if (!raw) return "";
    std::string s(raw);
    // Strip leading & trailing whitespace
    size_t start = 0;
    while (start < s.size() && (s[start] == ' ' || s[start] == '\t' || s[start] == '\r' || s[start] == '\n')) ++start;
    size_t end = s.size();
    while (end > start && (s[end - 1] == ' ' || s[end - 1] == '\t' || s[end - 1] == '\r' || s[end - 1] == '\n')) --end;
    if (start >= end) return "";
    std::string out;
    out.reserve(end - start);
    bool prev_nl = false;
    for (size_t i = start; i < end; ++i) {
        char c = s[i];
        if (c == '\r') continue;
        if (c == '\n') {
            if (!prev_nl) {
                out.push_back(' ');
                prev_nl = true;
            }
        } else {
            out.push_back(c);
            prev_nl = false;
        }
    }
    return out;
}

static jbyteArray to_jbyte_array(JNIEnv* env, const std::string& s) {
    if (env->ExceptionCheck()) return nullptr;
    const jsize len = static_cast<jsize>(s.size());
    jbyteArray arr = env->NewByteArray(len);
    if (arr != nullptr && len > 0) {
        env->SetByteArrayRegion(arr, 0, len, reinterpret_cast<const jbyte*>(s.data()));
    }
    return arr;
}

extern "C" JNIEXPORT jint JNICALL
Java_com_aniplayer_android_WhisperNative_nativeGetPerfCoreCount(
    JNIEnv* /* env */,
    jobject /* thiz */
) {
    std::lock_guard<std::mutex> lk(g_perf_mask_mu);
    init_perf_cpu_mask_locked();
    return g_perf_cpu_count;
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
    try {
        if (!model_path_j) return 0;
        const char* path = env->GetStringUTFChars(model_path_j, nullptr);
        if (!path || env->ExceptionCheck()) return 0;
        std::string path_str(path);
        env->ReleaseStringUTFChars(model_path_j, path);

        whisper_context_params cparams = whisper_context_default_params();
        cparams.use_gpu = false;    // ARM64 NEON + KleidiAI + llamafile CPU backend
        cparams.flash_attn = true;  // Avoids 54-108MB/layer 1500x1500 KQ DRAM cache thrashing
        whisper_context* ctx = whisper_init_from_file_with_params(path_str.c_str(), cparams);
        LOGI("whisper_init_from_file(%s, flash_attn=1) -> %p", path_str.c_str(), ctx);
        return reinterpret_cast<jlong>(ctx);
    } catch (const std::exception& e) {
        LOGE("nativeInitContext exception: %s", e.what());
        return 0;
    } catch (...) {
        LOGE("nativeInitContext unknown exception");
        return 0;
    }
}

extern "C" JNIEXPORT jstring JNICALL
Java_com_aniplayer_android_WhisperNative_nativeGetLastTimings(
    JNIEnv* env,
    jobject /* thiz */,
    jlong ctx_ptr
) {
    try {
        if (ctx_ptr == 0) return env->NewStringUTF("");
        auto* ctx = reinterpret_cast<whisper_context*>(ctx_ptr);
        whisper_timings* t = whisper_get_timings(ctx);
        if (!t) return env->NewStringUTF("");
        int enc_calls = g_last_enc_calls.load(std::memory_order_relaxed);
        char buf[128];
        if (enc_calls > 1) {
            std::snprintf(buf, sizeof(buf), "enc %.1fs×%d · dec %.0fms/t", t->encode_ms / 1000.0f, enc_calls, t->decode_ms);
        } else {
            std::snprintf(buf, sizeof(buf), "enc %.1fs · dec %.0fms/t", t->encode_ms / 1000.0f, t->decode_ms);
        }
        delete t; // whisper_get_timings allocates via new
        return env->NewStringUTF(buf);
    } catch (...) {
        return env->NewStringUTF("");
    }
}

extern "C" JNIEXPORT void JNICALL
Java_com_aniplayer_android_WhisperNative_nativeFreeContext(
    JNIEnv* /* env */,
    jobject /* thiz */,
    jlong ctx_ptr
) {
    try {
        if (ctx_ptr != 0) {
            whisper_free(reinterpret_cast<whisper_context*>(ctx_ptr));
        }
    } catch (...) {
        LOGE("nativeFreeContext exception");
    }
}

/**
 * Transcribes a single audio chunk (16kHz mono float PCM) and returns UTF-8 SRT bytes.
 * Pins thread affinity to BIG+MID performance cores during inference so child ggml pthreads
 * are never stranded on LITTLE cores, and restores original affinity on return.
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
    try {
        if (ctx_ptr == 0 || pcm_j == nullptr) {
            return to_jbyte_array(env, "");
        }
        if (g_abort_requested.load(std::memory_order_relaxed)) {
            return to_jbyte_array(env, "");
        }
        auto* ctx = reinterpret_cast<whisper_context*>(ctx_ptr);
        jsize len = env->GetArrayLength(pcm_j);
        // Skip very short (< 100ms) audio to avoid wasted encoder passes / mel errors
        if (len < 1600) {
            return to_jbyte_array(env, "");
        }

        std::vector<float> pcm(static_cast<size_t>(len));
        env->GetFloatArrayRegion(pcm_j, 0, len, pcm.data());
        if (env->ExceptionCheck()) return nullptr;

        // Sanitize any NaN/Inf samples before mel spectrogram
        for (float& s : pcm) {
            if (!std::isfinite(s)) s = 0.0f;
        }

        std::string lang_str = "auto";
        if (lang_j) {
            const char* lang_c = env->GetStringUTFChars(lang_j, nullptr);
            if (env->ExceptionCheck()) return nullptr;
            if (lang_c) {
                lang_str.assign(lang_c);
                env->ReleaseStringUTFChars(lang_j, lang_c);
            }
        }

        // Validate language string against whisper's vocabulary (prevents corrupt <|sot|> prompt)
        const char* validated_lang = nullptr;
        if (!lang_str.empty() && lang_str != "auto") {
            if (whisper_lang_id(lang_str.c_str()) >= 0) {
                validated_lang = lang_str.c_str();
            } else {
                LOGE("Invalid whisper language '%s', falling back to auto", lang_str.c_str());
            }
        }

        // Pin calling thread to BIG+MID performance cores so ggml child pthreads inherit BIG+MID affinity
        cpu_set_t prev_mask;
        bool had_prev_mask = (sched_getaffinity(0, sizeof(prev_mask), &prev_mask) == 0);
        int perf_cores = 4;
        {
            std::lock_guard<std::mutex> lk(g_perf_mask_mu);
            init_perf_cpu_mask_locked();
            perf_cores = g_perf_cpu_count;
            sched_setaffinity(0, sizeof(g_perf_cpu_mask), &g_perf_cpu_mask);
        }

        const auto t_start = std::chrono::steady_clock::now();
        const double audio_s = static_cast<double>(pcm.size()) / 16000.0;
        const int clamped_threads = std::max(1, std::min(n_threads > 0 ? static_cast<int>(n_threads) : perf_cores, 8));

        whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
        params.n_threads = clamped_threads;
        params.print_progress = false;
        params.print_realtime = false;
        params.print_timestamps = false;
        params.print_special = false;
        params.translate = (translate_to_en == JNI_TRUE);
        params.no_context = true;
        params.single_segment = false;
        params.greedy.best_of = 1;
        params.temperature = 0.0f;
        params.temperature_inc = 0.0f;
        params.max_tokens = 0;          // 0 = upstream 220-token cap; avoids 2-4x redundant encoder re-runs
        params.suppress_blank = true;
        params.suppress_nst = false;
        params.no_speech_thold = 0.65f;
        params.entropy_thold = 2.4f;
        params.logprob_thold = -1.0f;
        params.language = validated_lang;
        ChunkRunState run_state;
        run_state.encoder_calls = 0;
        run_state.max_encoder_calls = 2;

        params.abort_callback = ggml_abort_cb;
        params.abort_callback_user_data = nullptr;
        params.encoder_begin_callback = encoder_begin_cb;
        params.encoder_begin_callback_user_data = &run_state;

        const int max_audio_ctx = whisper_n_audio_ctx(ctx);
        if (audio_s < 26.0 && max_audio_ctx > 128) {
            int ctx_frames = ((static_cast<int>(std::ceil(audio_s * 50.0)) + 64 + 63) & ~63);
            params.audio_ctx = std::min(max_audio_ctx, std::max(128, ctx_frames));
        }

        whisper_reset_timings(ctx);
        int rc = whisper_full(ctx, params, pcm.data(), static_cast<int>(pcm.size()));
        g_last_enc_calls.store(run_state.encoder_calls, std::memory_order_relaxed);

        if (had_prev_mask) {
            sched_setaffinity(0, sizeof(prev_mask), &prev_mask);
        }

        const double elapsed_s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t_start).count();
        LOGI("whisper_full(%.1fs, threads=%d, enc_calls=%d, lang=%s, audio_ctx=%d, rc=%d) took %.2fs (%.1fx realtime)",
             audio_s, params.n_threads, run_state.encoder_calls, validated_lang ? validated_lang : "auto",
             params.audio_ctx, rc, elapsed_s, elapsed_s > 0.001 ? audio_s / elapsed_s : 0.0);

        if (rc != 0 || g_abort_requested.load(std::memory_order_relaxed)) {
            if (rc != 0 && !g_abort_requested.load(std::memory_order_relaxed)) {
                LOGE("whisper_full failed with rc=%d", rc);
            }
            return to_jbyte_array(env, "");
        }

        std::ostringstream srt;
        int n_seg = whisper_full_n_segments(ctx);
        int idx = start_index > 0 ? start_index : 1;
        const int64_t chunk_end_ms = offset_ms + static_cast<int64_t>(audio_s * 1000.0) + 500;
        for (int i = 0; i < n_seg; ++i) {
            std::string clean = sanitize_srt_text(whisper_full_get_segment_text(ctx, i));
            if (clean.empty()) continue;
            int64_t t0_ms = std::max<int64_t>(0, whisper_full_get_segment_t0(ctx, i) * 10 + offset_ms);
            int64_t t1_ms = std::max<int64_t>(0, whisper_full_get_segment_t1(ctx, i) * 10 + offset_ms);
            if (t1_ms <= t0_ms) t1_ms = t0_ms + 500;
            if (t1_ms > chunk_end_ms) t1_ms = chunk_end_ms;
            srt << idx++ << "\n"
                << format_srt_time_ms(t0_ms) << " --> " << format_srt_time_ms(t1_ms) << "\n"
                << clean << "\n\n";
        }
        return to_jbyte_array(env, srt.str());
    } catch (const std::exception& e) {
        LOGE("nativeTranscribeChunkBytes exception: %s", e.what());
        return to_jbyte_array(env, "");
    } catch (...) {
        LOGE("nativeTranscribeChunkBytes unknown exception");
        return to_jbyte_array(env, "");
    }
}
