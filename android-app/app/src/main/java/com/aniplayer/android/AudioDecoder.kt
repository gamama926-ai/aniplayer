package com.aniplayer.android

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.os.Build
import android.util.Log
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.nio.ByteOrder
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/**
 * Zero-OOM streaming audio decoder: decodes local video/audio (MP4/TS/MKV/M4A/AAC/MP3/WAV)
 * directly to a 16kHz mono signed 16-bit LE PCM file on disk using Android's MediaExtractor + MediaCodec.
 * Peak Java heap usage is < 256 KB regardless of episode length.
 */
object AudioDecoder {
    const val TARGET_RATE = 16_000

    fun decodeTo16kMonoPcm16File(
        filePath: String,
        outPcmFile: File,
        maxDurationSec: Int = 3600,
        isCancelled: () -> Boolean = { false },
        onProgress: (Float) -> Unit = {},
    ): Long {
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        var writtenSamples = 0L
        try {
            extractor.setDataSource(filePath)
            val audioTracks = mutableListOf<Pair<Int, MediaFormat>>()
            val foundMimes = mutableListOf<String>()
            for (i in 0 until extractor.trackCount) {
                val f = extractor.getTrackFormat(i)
                val mime = f.getString(MediaFormat.KEY_MIME) ?: continue
                foundMimes.add(mime)
                if (mime.startsWith("audio/")) {
                    audioTracks.add(i to f)
                }
            }
            if (audioTracks.isEmpty()) {
                val kb = runCatching { File(filePath).length() / 1024 }.getOrDefault(0L)
                error("Аудиодорожка не найдена (треки: ${foundMimes.ifEmpty { listOf("нет") }.joinToString()}, ${kb} КБ)")
            }

            // Pick the first audio track that has a supported MediaCodec decoder (skips unsupported AC3/DTS if AAC/Opus exists)
            var audioTrack = -1
            var format: MediaFormat? = null
            var lastCodecErr: Throwable? = null
            for ((idx, fmt) in audioTracks) {
                val mime = fmt.getString(MediaFormat.KEY_MIME) ?: continue
                try {
                    val c = MediaCodec.createDecoderByType(mime)
                    c.configure(fmt, null, null, 0)
                    c.start()
                    codec = c
                    audioTrack = idx
                    format = fmt
                    break
                } catch (t: Throwable) {
                    lastCodecErr = t
                    Log.w("AudioDecoder", "Skipping unsupported audio track $idx ($mime): ${t.message}")
                }
            }
            if (codec == null || audioTrack < 0 || format == null) {
                error("Нет поддерживаемого декодера аудио (${foundMimes.joinToString()}): ${lastCodecErr?.message}")
            }
            extractor.selectTrack(audioTrack)

            var sampleRate = if (format.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                format.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8000)
            } else {
                48_000
            }
            var channels = if (format.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                format.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceIn(1, 8)
            } else {
                2
            }
            var pcmEncoding = if (format.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                format.getInteger(MediaFormat.KEY_PCM_ENCODING)
            } else {
                AudioFormat.ENCODING_PCM_16BIT
            }
            val durationUs = if (format.containsKey(MediaFormat.KEY_DURATION)) {
                format.getLong(MediaFormat.KEY_DURATION).coerceAtLeast(0L)
            } else {
                0L
            }

            val maxOutSamples = TARGET_RATE.toLong() * maxDurationSec.toLong()
            val info = MediaCodec.BufferInfo()
            var sawInputEos = false
            var sawOutputEos = false
            var eosIdleIters = 0
            var resampleAcc = 0.0
            var step = sampleRate.toDouble() / TARGET_RATE.toDouble()
            var frameMono = FloatArray(4096)
            val outChunk = ByteArray(16_384)
            var outChunkPos = 0
            var lastProgressMs = 0L
            var consecutiveErrors = 0
            var firstPtsUs = -1L

            fun recoverCodec(c: MediaCodec): Boolean {
                return runCatching {
                    c.reset()
                    c.configure(format, null, null, 0)
                    c.start()
                    true
                }.getOrDefault(false)
            }

            outPcmFile.parentFile?.mkdirs()
            BufferedOutputStream(FileOutputStream(outPcmFile), 65_536).use { out ->
                fun flushChunk() {
                    if (outChunkPos > 0) {
                        out.write(outChunk, 0, outChunkPos)
                        outChunkPos = 0
                    }
                }

                fun writeSample16(s16: Int) {
                    val clamped = s16.coerceIn(-32768, 32767)
                    if (outChunkPos + 2 > outChunk.size) flushChunk()
                    outChunk[outChunkPos++] = (clamped and 0xFF).toByte()
                    outChunk[outChunkPos++] = ((clamped shr 8) and 0xFF).toByte()
                    writtenSamples++
                }

                while (!sawOutputEos && writtenSamples < maxOutSamples) {
                    if (isCancelled()) break

                    // Feed up to 8 input buffers per iteration to keep MediaCodec saturated
                    var fed = 0
                    var inTimeout = if (sawInputEos) 0L else 2_000L
                    while (!sawInputEos && fed < 8) {
                        val inIdx = codec.dequeueInputBuffer(inTimeout)
                        inTimeout = 0L
                        if (inIdx < 0) break
                        val buf = codec.getInputBuffer(inIdx)
                        if (buf == null) {
                            codec.queueInputBuffer(inIdx, 0, 0, 0, 0)
                            break
                        }
                        buf.clear()
                        val sz = try {
                            extractor.readSampleData(buf, 0)
                        } catch (e: IllegalArgumentException) {
                            Log.w("AudioDecoder", "Skipping oversized/bad audio sample: ${e.message}")
                            extractor.advance()
                            codec.queueInputBuffer(inIdx, 0, 0, 0, 0)
                            fed++
                            continue
                        }
                        if (sz < 0) {
                            codec.queueInputBuffer(inIdx, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            sawInputEos = true
                            break
                        } else {
                            val pts = extractor.sampleTime.coerceAtLeast(0L)
                            if (firstPtsUs < 0L) firstPtsUs = pts
                            try {
                                codec.queueInputBuffer(inIdx, 0, sz, pts, 0)
                                consecutiveErrors = 0
                            } catch (ce: MediaCodec.CodecException) {
                                consecutiveErrors++
                                Log.w("AudioDecoder", "CodecException on input: ${ce.diagnosticInfo}")
                                if (ce.isRecoverable && consecutiveErrors < 4 && recoverCodec(codec)) {
                                    extractor.advance()
                                    break
                                } else {
                                    error("Ошибка декодера аудио: ${ce.diagnosticInfo}")
                                }
                            }
                            extractor.advance()
                            fed++
                            if (durationUs > 0L) {
                                val now = System.currentTimeMillis()
                                if (now - lastProgressMs >= 250L) {
                                    lastProgressMs = now
                                    val relPts = (pts - firstPtsUs).coerceAtLeast(0L)
                                    onProgress((relPts.toFloat() / durationUs.toFloat()).coerceIn(0f, 0.99f))
                                }
                            }
                        }
                    }

                    // Drain all ready output buffers per iteration
                    var drainedAny = false
                    var drainTimeout = 2_000L
                    while (!sawOutputEos && writtenSamples < maxOutSamples) {
                        val outIdx = try {
                            codec.dequeueOutputBuffer(info, drainTimeout)
                        } catch (ce: MediaCodec.CodecException) {
                            consecutiveErrors++
                            Log.w("AudioDecoder", "CodecException on output: ${ce.diagnosticInfo}")
                            if (ce.isRecoverable && consecutiveErrors < 4) {
                                if (sawInputEos) {
                                    sawOutputEos = true
                                    break
                                }
                                if (recoverCodec(codec)) break
                            }
                            error("Ошибка декодера аудио: ${ce.diagnosticInfo}")
                        }
                        drainTimeout = 0L
                        when {
                            outIdx == MediaCodec.INFO_TRY_AGAIN_LATER -> break
                            outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                                val nf = codec.outputFormat
                                if (nf.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                                    sampleRate = nf.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8000)
                                }
                                if (nf.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                                    channels = nf.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceIn(1, 8)
                                }
                                if (nf.containsKey(MediaFormat.KEY_PCM_ENCODING)) {
                                    pcmEncoding = nf.getInteger(MediaFormat.KEY_PCM_ENCODING)
                                }
                                step = sampleRate.toDouble() / TARGET_RATE.toDouble()
                                resampleAcc = 0.0
                            }
                            outIdx >= 0 -> {
                                drainedAny = true
                                val isConfig = (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0
                                val outBuf = if (!isConfig) codec.getOutputBuffer(outIdx) else null
                                if (outBuf != null && info.size > 0) {
                                    outBuf.clear()
                                    val end = (info.offset + info.size).coerceIn(0, outBuf.capacity())
                                    val start = info.offset.coerceIn(0, end)
                                    outBuf.limit(end)
                                    outBuf.position(start)
                                    outBuf.order(ByteOrder.LITTLE_ENDIAN)
                                    val ch = channels.coerceAtLeast(1)
                                    val chNorm = if (ch <= 2) ch.toFloat() else sqrt(ch.toDouble()).toFloat()
                                    val win = step.toInt().coerceAtLeast(1)

                                    when {
                                        pcmEncoding == AudioFormat.ENCODING_PCM_FLOAT -> {
                                            val fb = outBuf.asFloatBuffer()
                                            val frames = fb.remaining() / ch
                                            if (frames > 0) {
                                                if (frameMono.size < frames) frameMono = FloatArray(frames)
                                                for (f in 0 until frames) {
                                                    var sum = 0f
                                                    val base = f * ch
                                                    for (c in 0 until ch) {
                                                        val v = fb.get(base + c)
                                                        if (v.isFinite()) sum += v
                                                    }
                                                    frameMono[f] = (sum / chNorm).coerceIn(-1f, 1f)
                                                }
                                                var pos = resampleAcc
                                                while (pos < frames && writtenSamples < maxOutSamples) {
                                                    val idx = min(pos.toInt(), frames - 1)
                                                    val endIdx = min(idx + win, frames)
                                                    var acc = 0f
                                                    for (k in idx until endIdx) acc += frameMono[k]
                                                    val avg = acc / (endIdx - idx).coerceAtLeast(1)
                                                    val s16 = if (avg.isFinite()) (avg * 32767f).roundToInt() else 0
                                                    writeSample16(s16)
                                                    pos += step
                                                }
                                                resampleAcc = pos - frames
                                            }
                                        }
                                        pcmEncoding == AudioFormat.ENCODING_PCM_8BIT -> {
                                            val frames = outBuf.remaining() / ch
                                            if (frames > 0) {
                                                var pos = resampleAcc
                                                while (pos < frames && writtenSamples < maxOutSamples) {
                                                    val idx = min(pos.toInt(), frames - 1)
                                                    val base = start + idx * ch
                                                    var sum = 0
                                                    for (c in 0 until ch) sum += ((outBuf.get(base + c).toInt() and 0xFF) - 128) shl 8
                                                    writeSample16((sum / chNorm).toInt())
                                                    pos += step
                                                }
                                                resampleAcc = pos - frames
                                            }
                                        }
                                        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && pcmEncoding == AudioFormat.ENCODING_PCM_24BIT_PACKED -> {
                                            val frames = outBuf.remaining() / (ch * 3)
                                            if (frames > 0) {
                                                var pos = resampleAcc
                                                while (pos < frames && writtenSamples < maxOutSamples) {
                                                    val idx = min(pos.toInt(), frames - 1)
                                                    val base = start + idx * ch * 3
                                                    var sum = 0
                                                    for (c in 0 until ch) {
                                                        val b1 = outBuf.get(base + c * 3 + 1).toInt() and 0xFF
                                                        val b2 = outBuf.get(base + c * 3 + 2).toInt()
                                                        sum += (b2 shl 8) or b1
                                                    }
                                                    writeSample16((sum / chNorm).toInt())
                                                    pos += step
                                                }
                                                resampleAcc = pos - frames
                                            }
                                        }
                                        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && pcmEncoding == AudioFormat.ENCODING_PCM_32BIT -> {
                                            val ib = outBuf.asIntBuffer()
                                            val frames = ib.remaining() / ch
                                            if (frames > 0) {
                                                var pos = resampleAcc
                                                while (pos < frames && writtenSamples < maxOutSamples) {
                                                    val idx = min(pos.toInt(), frames - 1)
                                                    val base = idx * ch
                                                    var sum = 0L
                                                    for (c in 0 until ch) sum += (ib.get(base + c) shr 16)
                                                    writeSample16((sum / chNorm).toInt())
                                                    pos += step
                                                }
                                                resampleAcc = pos - frames
                                            }
                                        }
                                        else -> {
                                            // Fast-path 16-bit LE PCM with boxcar averaging over decimation window (anti-aliasing!)
                                            val sb = outBuf.asShortBuffer()
                                            val frames = sb.remaining() / ch
                                            if (frames > 0) {
                                                var pos = resampleAcc
                                                while (pos < frames && writtenSamples < maxOutSamples) {
                                                    val idx = min(pos.toInt(), frames - 1)
                                                    val endIdx = min(idx + win, frames)
                                                    var acc = 0
                                                    for (k in idx until endIdx) {
                                                        val base = k * ch
                                                        acc += when (ch) {
                                                            1 -> sb.get(base).toInt()
                                                            2 -> (sb.get(base).toInt() + sb.get(base + 1).toInt()) shr 1
                                                            else -> {
                                                                var s = 0
                                                                for (c in 0 until ch) s += sb.get(base + c).toInt()
                                                                (s / chNorm).toInt()
                                                            }
                                                        }
                                                    }
                                                    writeSample16(acc / (endIdx - idx).coerceAtLeast(1))
                                                    pos += step
                                                }
                                                resampleAcc = pos - frames
                                            }
                                        }
                                    }
                                }
                                codec.releaseOutputBuffer(outIdx, false)
                                if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                                    sawOutputEos = true
                                }
                            }
                            else -> break
                        }
                    }

                    // Guard against buggy OEM codecs that never emit output EOS after input EOS
                    if (sawInputEos && !drainedAny) {
                        eosIdleIters++
                        if (eosIdleIters > 200) {
                            Log.w("AudioDecoder", "Output EOS timeout after input EOS; finishing with $writtenSamples samples")
                            break
                        }
                    } else if (drainedAny) {
                        eosIdleIters = 0
                    }
                }
                flushChunk()
                out.flush()
            }
            if (!isCancelled()) onProgress(1f)
            return writtenSamples
        } finally {
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            runCatching { extractor.release() }
        }
    }
}
