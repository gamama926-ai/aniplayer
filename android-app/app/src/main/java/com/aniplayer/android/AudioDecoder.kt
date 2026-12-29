package com.aniplayer.android

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import java.nio.ByteOrder
import kotlin.math.min

/**
 * Decodes local video/audio files (MP4/MKV/M4A/AAC/MP3/WAV) into 16kHz mono FloatArray PCM
 * using Android's hardware-accelerated MediaExtractor + MediaCodec for whisper.cpp.
 */
object AudioDecoder {
    private const val TARGET_RATE = 16_000

    fun decodeTo16kMono(filePath: String, maxDurationSec: Int = 1800): FloatArray {
        val extractor = MediaExtractor()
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
            extractor.release()
            val kb = runCatching { java.io.File(filePath).length() / 1024 }.getOrDefault(0L)
            error("Аудиодорожка не найдена (треки: ${foundMimes.ifEmpty { listOf("нет") }.joinToString()}, ${kb} КБ)")
        }
        extractor.selectTrack(audioTrack)
        val mime = format.getString(MediaFormat.KEY_MIME)!!
        var sampleRate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)

        val codec = MediaCodec.createDecoderByType(mime)
        codec.configure(format, null, null, 0)
        codec.start()

        val monoSamples = ArrayList<Float>(TARGET_RATE * 60)
        val maxOut = TARGET_RATE * maxDurationSec
        val info = MediaCodec.BufferInfo()
        var sawInputEos = false
        var sawOutputEos = false
        var resampleAcc = 0.0
        var step = sampleRate.toDouble() / TARGET_RATE.toDouble()

        try {
            while (!sawOutputEos && monoSamples.size < maxOut) {
                if (!sawInputEos) {
                    val inIdx = codec.dequeueInputBuffer(10_000)
                    if (inIdx >= 0) {
                        val buf = codec.getInputBuffer(inIdx)!!
                        val sz = extractor.readSampleData(buf, 0)
                        if (sz < 0) {
                            codec.queueInputBuffer(inIdx, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            sawInputEos = true
                        } else {
                            codec.queueInputBuffer(inIdx, 0, sz, extractor.sampleTime, 0)
                            extractor.advance()
                        }
                    }
                }
                val outIdx = codec.dequeueOutputBuffer(info, 10_000)
                when {
                    outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        val nf = codec.outputFormat
                        sampleRate = nf.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                        channels = nf.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                        step = sampleRate.toDouble() / TARGET_RATE.toDouble()
                    }
                    outIdx >= 0 -> {
                        val outBuf = codec.getOutputBuffer(outIdx)
                        if (outBuf != null && info.size > 0) {
                            outBuf.position(info.offset)
                            outBuf.limit(info.offset + info.size)
                            val shortBuf = outBuf.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                            val totalShorts = shortBuf.remaining()
                            val frames = totalShorts / channels.coerceAtLeast(1)
                            val frameMono = FloatArray(frames)
                            for (f in 0 until frames) {
                                var sum = 0f
                                for (c in 0 until channels) {
                                    sum += shortBuf.get(f * channels + c) / 32768f
                                }
                                frameMono[f] = sum / channels.coerceAtLeast(1)
                            }
                            var pos = resampleAcc
                            while (pos < frames && monoSamples.size < maxOut) {
                                val idx = min(pos.toInt(), frames - 1)
                                monoSamples.add(frameMono[idx])
                                pos += step
                            }
                            resampleAcc = pos - frames
                        }
                        codec.releaseOutputBuffer(outIdx, false)
                        if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                            sawOutputEos = true
                        }
                    }
                }
            }
        } finally {
            codec.stop()
            codec.release()
            extractor.release()
        }

        return FloatArray(monoSamples.size) { monoSamples[it] }
    }
}
