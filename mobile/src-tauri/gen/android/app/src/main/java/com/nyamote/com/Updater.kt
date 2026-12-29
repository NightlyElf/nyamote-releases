package com.nyamote.com

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageInfo
import android.os.Build
import android.webkit.JavascriptInterface
import androidx.core.content.FileProvider
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread
import org.json.JSONObject

/**
 * Updates the app when the person asks for it. The page only names a version: the file always comes from our own
 * releases on GitHub. Android then asks before it installs, and refuses a file that isn't signed with this app's key.
 */
class Updater(private val activity: Activity) {
  private val lock = Any()
  private var state = "idle"
  private var percent = 0
  private val dir = File(activity.cacheDir, "update")

  init {
    // After an update its file is of no use any more.
    thread(name = "update-clean") { dir.listFiles()?.forEach { if (!isNewer(it)) it.delete() } }
  }

  private fun set(to: String, done: Int = 0) = synchronized(lock) {
    state = to
    percent = done
  }

  @JavascriptInterface
  fun version(): String = BuildConfig.VERSION_NAME

  /** `state`: idle, loading (with `percent`), ready (Android has the file), offline, broken or failed. */
  @JavascriptInterface
  fun status(): String = synchronized(lock) { JSONObject().put("state", state).put("percent", percent).toString() }

  @JavascriptInterface
  fun start(version: String) {
    if (!VERSION.matches(version)) return
    synchronized(lock) {
      if (state == "loading") return
      state = "loading"
      percent = 0
    }
    thread(name = "update") {
      try {
        // The first time, Android may send people to its settings and back here: then the file is there already.
        val apk = File(dir, "Nyamote_$version.apk")
        if (!isNewer(apk)) load(version, apk)
        if (isNewer(apk)) install(apk) else { apk.delete(); set("broken") }
      } catch (e: IOException) {
        set("offline")
      } catch (e: Exception) {
        set("failed")
      }
    }
  }

  private fun load(version: String, file: File) {
    // Only ever one: what an earlier update left goes first.
    dir.deleteRecursively()
    if (!dir.mkdirs()) throw IOException("no room")
    val part = File(dir, "part")
    val http = URL("$RELEASES/app-v$version/Nyamote_$version.apk").openConnection() as HttpURLConnection
    try {
      http.connectTimeout = 15_000
      http.readTimeout = 30_000
      if (http.responseCode != 200) throw IOException("answer ${http.responseCode}")
      val size = http.contentLength
      if (size > MOST) throw IOException("too big")
      var got = 0L
      http.inputStream.use { from ->
        part.outputStream().use { to ->
          val some = ByteArray(64 * 1024)
          while (true) {
            val n = from.read(some)
            if (n < 0) break
            got += n
            if (got > MOST) throw IOException("too big")
            to.write(some, 0, n)
            if (size > 0) set("loading", (got * 100 / size).toInt())
          }
        }
      }
      if (size > 0 && got != size.toLong()) throw IOException("cut off")
    } finally {
      http.disconnect()
    }
    if (!part.renameTo(file)) throw IOException("no room")
  }

  /** Whether the file is this app, in a newer version. Android checks the signature itself. */
  private fun isNewer(apk: File): Boolean {
    val pm = activity.packageManager
    val new = pm.getPackageArchiveInfo(apk.path, 0) ?: return false
    return new.packageName == activity.packageName && code(new) > code(pm.getPackageInfo(activity.packageName, 0))
  }

  @Suppress("DEPRECATION")
  private fun code(p: PackageInfo): Long = if (Build.VERSION.SDK_INT >= 28) p.longVersionCode else p.versionCode.toLong()

  private fun install(apk: File) {
    val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", apk)
    val ask = Intent(Intent.ACTION_VIEW)
      .setDataAndType(uri, "application/vnd.android.package-archive")
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    activity.runOnUiThread {
      try {
        activity.startActivity(ask)
        set("ready")
      } catch (e: Exception) {
        set("failed")
      }
    }
  }

  private companion object {
    const val RELEASES = "https://github.com/NightlyElf/nyamote-releases/releases/download"
    const val MOST = 200L * 1024 * 1024
    val VERSION = Regex("""\d{1,4}\.\d{1,4}\.\d{1,4}""")
  }
}
