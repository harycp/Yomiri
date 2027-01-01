package app.yomiri.reader

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.Build
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.provider.Settings
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.util.Base64
import app.tauri.plugin.JSObject
import java.security.MessageDigest
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    pruneShares(cacheDir)

    // Keep the entire WebView inside the usable screen, even on WebViews
    // that report zero CSS safe-area insets. Insets follow rotation and IME.
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val safe = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(content)
  }
}

private fun pruneShares(cache: File) {
  val now = System.currentTimeMillis()
  File(cache, "quote-shares").listFiles()?.filter { it.isFile && it.name.startsWith("yomiri-") }
    ?.sortedByDescending { it.lastModified() }?.forEachIndexed { index, file ->
      if (index >= 10 || now - file.lastModified() >= 3600000L) file.delete()
    }
}

@InvokeArg
class ShareArgs { lateinit var name: String }

@InvokeArg
class UpdateArgs {
  lateinit var name: String
  lateinit var version: String
  lateinit var digest: String
  lateinit var action: String
}

@Suppress("DEPRECATION")
private fun signer(info: PackageInfo): ByteArray {
  val certs = if (Build.VERSION.SDK_INT >= 28) info.signingInfo?.apkContentsSigners else info.signatures
  return MessageDigest.getInstance("SHA-256").digest(requireNotNull(certs).single().toByteArray())
}

@Suppress("DEPRECATION")
private fun code(info: PackageInfo) = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

@Suppress("DEPRECATION")
private fun verifyUpdate(host: Activity, args: UpdateArgs): File {
  require(Regex("yomiri-[a-zA-Z0-9_-]+[.]apk").matches(args.name))
  val dir = File(host.cacheDir, "app-updates")
  val apk = File(dir, args.name)
  require(apk.canonicalFile == apk.absoluteFile && apk.isFile && apk.length() in 1L..(96L * 1024 * 1024))
  val hash = MessageDigest.getInstance("SHA-256")
  apk.inputStream().use { input ->
    val buffer = ByteArray(65536)
    while (true) {
      val count = input.read(buffer)
      if (count < 0) break
      hash.update(buffer, 0, count)
    }
  }
  require(Base64.encodeToString(hash.digest(), Base64.NO_WRAP) == args.digest)
  val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES
  val current = host.packageManager.getPackageInfo(host.packageName, flags)
  val update = requireNotNull(host.packageManager.getPackageArchiveInfo(apk.path, flags))
  require(update.packageName == host.packageName && update.versionName == args.version && code(update) > code(current))
  require(MessageDigest.isEqual(signer(current), signer(update)))
  require((update.applicationInfo!!.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) == 0)
  return apk
}

@TauriPlugin
class ReaderActionsPlugin(private val host: Activity) : Plugin(host) {
  @Command
  fun readerAudio(invoke: Invoke) {
    host.runOnUiThread {
      try { ReaderAudio.dispatch(host, invoke) }
      catch (_: Exception) { invoke.reject("audio_unavailable") }
    }
  }

  @Command
  fun updateWifi(invoke: Invoke) {
    val manager = host.getSystemService(ConnectivityManager::class.java)
    val wifi = manager.getNetworkCapabilities(manager.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
    invoke.resolve(JSObject().apply { put("wifi", wifi) })
  }

  @Suppress("DEPRECATION")
  @Command
  fun updatePackage(invoke: Invoke) {
    val args = invoke.parseArgs(UpdateArgs::class.java)
    // Opening settings or handing off to Android is only allowed after a tap.
    if (args.action == "permission") {
      try {
        if (Build.VERSION.SDK_INT >= 26 && !host.packageManager.canRequestPackageInstalls()) {
          host.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + host.packageName)))
          invoke.resolve(JSObject().apply { put("status", "permission") })
        } else {
          invoke.resolve(JSObject().apply { put("status", "allowed") })
        }
      } catch (_: Exception) {
        invoke.reject("install_permission")
      }
      return
    }
    // Archive inspection and hashing must not stall the UI thread.
    Thread {
      try {
        val apk = verifyUpdate(host, args)
        host.runOnUiThread {
          try {
            if (args.action == "install") {
              val uri = FileProvider.getUriForFile(host, host.packageName + ".fileprovider", apk)
              host.startActivity(Intent(Intent.ACTION_INSTALL_PACKAGE, uri).apply {
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
              })
            }
            invoke.resolve(JSObject().apply { put("status", "ok") })
          } catch (_: Exception) {
            invoke.reject("install_failed")
          }
        }
      } catch (_: Exception) {
        invoke.reject("signature_invalid")
      }
    }.start()
  }

  @Command
  fun bookmarkFeedback(invoke: Invoke) {
    host.window.decorView.performHapticFeedback(android.view.HapticFeedbackConstants.VIRTUAL_KEY)
    invoke.resolve()
  }

  @Command
  fun share(invoke: Invoke) {
    try {
      val name = invoke.parseArgs(ShareArgs::class.java).name
      require(Regex("yomiri-[0-9a-f-]{36}[.]png").matches(name))
      val file = File(File(host.cacheDir, "quote-shares"), name)
      require(file.isFile)
      val uri = FileProvider.getUriForFile(host, host.packageName + ".fileprovider", file)
      val intent = Intent(Intent.ACTION_SEND).apply {
        type = "image/png"
        putExtra(Intent.EXTRA_STREAM, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      host.startActivity(Intent.createChooser(intent, null))
      pruneShares(host.cacheDir)
      android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ file.delete() }, 3600000L)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("Unable to share PNG")
    }
  }
}
