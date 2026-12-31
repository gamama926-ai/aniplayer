package com.aniplayer.android

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.util.Log
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.nio.ByteOrder
import kotlin.math.min
import kotlin.math.roundToInt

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
        onProgress: (Float) -> Unit = {},
    ): Long {
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        var writtenSamples = 0L
        try {
            extractor.setDataSource(filePath)
            var audioTrack = -1
            var format: MediaFormat? = null
            val foundMimes = mutableListOf<String>()
            for (i in 0 until extractor.trackCount) {
                val f = extractor.getTrackFormat(i)
                val mime = f.getString(MediaFormat.KEY_MIME) ?: continue
                foundMimes.add(mime)
                if (mime.startsWith("audio/")) {
                    audioTrack = i
                    format = f
                    break
                }
            }
            if (audioTrack < 0 || format == null) {
                val kb = runCatching { File(filePath).length() / 1024 }.getOrDefault(0L)
                error("Аудиодорожка не найдена (треки: ${foundMimes.ifEmpty { listOf("нет") }.joinToString()}, ${kb} КБ)")
            }
            extractor.selectTrack(audioTrack)
            val mime = format.getString(MediaFormat.KEY_MIME)!!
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

            codec = MediaCodec.createDecoderByType(mime)
            codec.configure(format, null, null, 0)
            codec.start()

            val maxOutSamples = TARGET_RATE.toLong() * maxDurationSec.toLong()
            val info = MediaCodec.BufferInfo()
            var sawInputEos = false
            var sawOutputEos = false
            var resampleAcc = 0.0
            var step = sampleRate.toDouble() / TARGET_RATE.toDouble()
            var frameMono = FloatArray(4096)
            val outChunk = ByteArray(16_384)
            var outChunkPos = 0
            var lastProgressMs = 0L
            var consecutiveErrors = 0

            outPcmFile.parentFile?.mkdirs()
            BufferedOutputStream(FileOutputStream(outPcmFile), 65_536).use { out ->
                fun flushChunk() {
                    if (outChunkPos > 0) {
                        out.write(outChunk, 0, outChunkPos)
                        outChunkPos = 0
                    }
                }

                while (!sawOutputEos && writtenSamples < maxOutSamples) {
                    if (!sawInputEos) {
                        val inIdx = codec.dequeueInputBuffer(2_000)
                        if (inIdx >= 0) {
                            val buf = codec.getInputBuffer(inIdx)
                            if (buf != null) {
                                buf.clear()
                                val sz = try {
                                    extractor.readSampleData(buf, 0)
                                } catch (e: IllegalArgumentException) {
                                    // Oversized or malformed packet at HLS segment boundary — skip sample
                                    Log.w("AudioDecoder", "Skipping oversized/bad audio sample: ${e.message}")
                                    extractor.advance()
                                    codec.queueInputBuffer(inIdx, 0, 0, 0, 0)
                                    continue
                                }
                                if (sz < 0) {
                                    codec.queueInputBuffer(inIdx, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                    sawInputEos = true
                                } else {
                                    val pts = extractor.sampleTime.coerceAtLeast(0L)
                                    val flags = if ((extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC) != 0) 0 else 0
                                    try {
                                        codec.queueInputBuffer(inIdx, 0, sz, pts, flags)
                                        consecutiveErrors = 0
                                    } catch (ce: MediaCodec.CodecException) {
                                        consecutiveErrors++
                                        Log.w("AudioDecoder", "CodecException on input: ${ce.diagnosticInfo}")
                                        if (ce.isRecoverable && consecutiveErrors < 5) {
                                            codec.flush()
                                        } else {
                                            error("Ошибка декодера аудио: ${ce.diagnosticInfo}")
                                        }
                                    }
                                    extractor.advance()
                                    if (durationUs > 0L) {
                                        val now = System.currentTimeMillis()
                                        if (now - lastProgressMs >= 200L) {
                                            lastProgressMs = now
                                            onProgress((pts.toFloat() / durationUs.toFloat()).coerceIn(0f, 0.99f))
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Drain all ready output buffers per iteration (eliminates 10ms polling stalls)
                    var drainTimeout = 2_000L
                    while (!sawOutputEos && writtenSamples < maxOutSamples) {
                        val outIdx = try {
                            codec.dequeueOutputBuffer(info, drainTimeout)
                        } catch (ce: MediaCodec.CodecException) {
                            consecutiveErrors++
                            Log.w("AudioDecoder", "CodecException on output: ${ce.diagnosticInfo}")
                            if (ce.isRecoverable && consecutiveErrors < 5) {
                                if (sawInputEos) {
                                    sawOutputEos = true
                                    break
                                }
                                codec.flush()
                                break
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
                            }
                            outIdx >= 0 -> {
                                val isConfig = (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0
                                val outBuf = if (!isConfig) codec.getOutputBuffer(outIdx) else null
                                if (outBuf != null && info.size > 0) {
                                    outBuf.clear()
                                    val end = (info.offset + info.size).coerceIn(0, outBuf.capacity())
                                    val start = info.offset.coerceIn(0, end)
                                    outBuf.limit(end)
                                    outBuf.position(start)
                                    val ch = channels.coerceAtLeast(1)
                                    if (pcmEncoding == AudioFormat.ENCODING_PCM_FLOAT) {
                                        val fb = outBuf.order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
                                        val frames = fb.remaining() / ch
                                        if (frames > 0) {
                                            if (frameMono.size < frames) frameMono = FloatArray(frames)
                                            for (f in 0 until frames) {
                                                var sum = 0f
                                                val base = f * ch
                                                for (c in 0 until ch) sum += fb.get(base + c)
                                                frameMono[f] = (sum / ch).coerceIn(-1f, 1f)
                                            }
                                            var pos = resampleAcc
                                            while (pos < frames && writtenSamples < maxOutSamples) {
                                                val idx = min(pos.toInt(), frames - 1)
                                                val s16 = (frameMono[idx] * 32767f).roundToInt().coerceIn(-32768, 32767)
                                                if (outChunkPos + 2 > outChunk.size) flushChunk()
                                                outChunk[outChunkPos++] = (s16 and 0xFF).toByte()
                                                outChunk[outChunkPos++] = ((s16 shr 8) and 0xFF).toByte()
                                                writtenSamples++
                                                pos += step
                                            }
                                            resampleAcc = pos - frames
                                        }
                                    } else {
                                        // Zero-allocation integer fast-path for 16-bit PCM (99% of AAC/MP3 streams)
                                        val sb = outBuf.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                                        val frames = sb.remaining() / ch
                                        if (frames > 0) {
                                            var pos = resampleAcc
                                            while (pos < frames && writtenSamples < maxOutSamples) {
                                                val idx = min(pos.toInt(), frames - 1)
                                                val base = idx * ch
                                                val s16 = if (ch == 1) {
                                                    sb.get(base).toInt()
                                                } else if (ch == 2) {
                                                    (sb.get(base).toInt() + sb.get(base + 1).toInt()) shr 1
                                                } else {
                                                    var sum = 0
                                                    for (c in 0 until ch) sum += sb.get(base + c).toInt()
                                                    sum / ch
                                                }
                                                if (outChunkPos + 2 > outChunk.size) flushChunk()
                                                outChunk[outChunkPos++] = (s16 and 0xFF).toByte()
                                                outChunk[outChunkPos++] = ((s16 shr 8) and 0xFF).toByte()
                                                writtenSamples++
                                                pos += step
                                            }
                                            resampleAcc = pos - frames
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
                }
                flushChunk()
                out.flush()
            }
            onProgress(1f)
            return writtenSamples
        } finally {
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            runCatching { extractor.release() }
        }
    }
}
