package app.yomiri.reader

import android.app.Activity
import android.content.Intent
import android.os.Bundle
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

@TauriPlugin
class ReaderActionsPlugin(private val host: Activity) : Plugin(host) {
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
