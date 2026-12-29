package com.nyamote.com

import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    setBars(false)
    super.onCreate(savedInstanceState)
    // Keep the page clear of the status bar, the gesture bar, a notch and the keyboard. The insets end
    // here, so the page's own env(safe-area-inset-*) are 0 and nothing is counted twice.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { view, insets ->
      val i = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      view.setPadding(i.left, i.top, i.right, i.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    webView.addJavascriptInterface(Bars(), "NyamoteBars")
    webView.addJavascriptInterface(Updater(this), "NyamoteUpdate")
  }

  /** Which bar icons fit: the theme is picked in the app, not by the phone. */
  private fun setBars(light: Boolean) {
    val clear = Color.TRANSPARENT
    val style = if (light) SystemBarStyle.light(clear, clear) else SystemBarStyle.dark(clear)
    enableEdgeToEdge(style, style)
  }

  inner class Bars {
    /** The page's theme: `background` is #rrggbb and fills the space behind the bars. */
    @JavascriptInterface
    fun setTheme(light: Boolean, background: String) {
      val color = try {
        Color.parseColor(background)
      } catch (e: IllegalArgumentException) {
        return
      }
      runOnUiThread {
        setBars(light)
        window.decorView.setBackgroundColor(color)
      }
    }
  }
}
