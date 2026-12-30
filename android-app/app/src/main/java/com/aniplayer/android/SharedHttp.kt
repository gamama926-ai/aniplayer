package com.aniplayer.android

import okhttp3.OkHttpClient
import java.util.concurrent.TimeUnit

/**
 * Single shared OkHttpClient instance across the entire app so connection pools
 * and thread dispatchers are reused instead of spawning 5 separate pools.
 */
object SharedHttp {
    val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(12, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .followRedirects(true)
        .followSslRedirects(true)
        .build()

    fun withReadTimeout(seconds: Long): OkHttpClient =
        client.newBuilder().readTimeout(seconds, TimeUnit.SECONDS).build()
}
