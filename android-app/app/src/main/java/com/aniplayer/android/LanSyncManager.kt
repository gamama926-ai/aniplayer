package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.File
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.util.concurrent.TimeUnit

object LanSyncManager {
    private const val DISCOVERY_PORT = 47777
    private const val DISCOVER_MAGIC = "ANIPLAYER_DISCOVER_V1"

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    private val http = SharedHttp.withReadTimeout(10)
    private val fileLock = Any()

    fun loadLocalState(context: Context): SyncPayload = synchronized(fileLock) {
        val file = File(context.filesDir, "aniplayer_sync_state.json")
        if (!file.exists()) return@synchronized SyncPayload()
        runCatching {
            json.decodeFromString<SyncPayload>(file.readText())
        }.getOrDefault(SyncPayload())
    }

    fun saveLocalState(context: Context, state: SyncPayload) = synchronized(fileLock) {
        val file = File(context.filesDir, "aniplayer_sync_state.json")
        val tmp = File(context.filesDir, "aniplayer_sync_state.${System.nanoTime()}.tmp")
        runCatching {
            tmp.writeText(json.encodeToString(state))
            if (!tmp.renameTo(file)) {
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
        }.onFailure { tmp.delete() }
    }

    /**
     * Broadcasts UDP discovery on the same Wi-Fi router (port 47777).
     * Automatically finds PC AniPlayer regardless of which HTTP port (47778..47788) it bound.
     */
    suspend fun discoverPeers(): List<PeerInfo> = withContext(Dispatchers.IO) {
        val found = mutableListOf<PeerInfo>()
        runCatching {
            DatagramSocket().use { sock ->
                sock.broadcast = true
                sock.soTimeout = 700
                val data = DISCOVER_MAGIC.toByteArray(Charsets.UTF_8)
                val packet = DatagramPacket(
                    data,
                    data.size,
                    InetAddress.getByName("255.255.255.255"),
                    DISCOVERY_PORT
                )
                sock.send(packet)

                val buf = ByteArray(2048)
                val deadline = System.currentTimeMillis() + 1500L
                while (System.currentTimeMillis() < deadline) {
                    val reply = DatagramPacket(buf, buf.size)
                    try {
                        sock.receive(reply)
                    } catch (_: java.net.SocketTimeoutException) {
                        break
                    } catch (_: Exception) {
                        break
                    }
                    val txt = String(reply.data, 0, reply.length, Charsets.UTF_8)
                    val info = runCatching { json.decodeFromString<PeerInfo>(txt) }.getOrNull() ?: continue
                    val ip = reply.address.hostAddress ?: info.ip
                    val withIp = info.copy(ip = ip)
                    if (found.none { it.deviceId == withIp.deviceId }) {
                        found.add(withIp)
                    }
                }
            }
        }
        found
    }

    /**
     * Two-way CRDT sync with PC AniPlayer over local Wi-Fi HTTP (/api/sync).
     */
    suspend fun syncWithPeer(
        context: Context,
        baseUrl: String,
        local: SyncPayload,
    ): Result<SyncPayload> = withContext(Dispatchers.IO) {
        runCatching {
            val url = "${baseUrl.trimEnd('/')}/api/sync"
            val body = json.encodeToString(local)
                .toRequestBody("application/json; charset=utf-8".toMediaType())
            val req = Request.Builder().url(url).post(body).build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) {
                    error("HTTP ${resp.code}")
                }
                val respText = resp.body?.string() ?: error("Empty response")
                val merged = json.decodeFromString<SyncPayload>(respText)
                val localHadData = local.vocab.isNotEmpty() || local.history.isNotEmpty() || local.bookmarks.isNotEmpty()
                val mergedEmpty = merged.vocab.isEmpty() && merged.history.isEmpty() && merged.bookmarks.isEmpty()
                if (localHadData && mergedEmpty) {
                    error("Некорректный пустой ответ синхронизации")
                }
                saveLocalState(context, merged)
                merged
            }
        }
    }
}
