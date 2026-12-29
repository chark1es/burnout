package dev.spwnd.burnout

import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.os.SystemClock
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsAnimationCompat

class MainActivity : TauriActivity() {
    private var safe = Insets.NONE
    private var keyboard = 0
    private var page: WebView? = null
    private var backDeadline = 0L
    private val back = object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
            val view = page ?: return
            val now = SystemClock.elapsedRealtime()
            if (!hasWindowFocus() || now < backDeadline) return

            // Bound both the queued JS action and its reply. Keep the deadline
            // after a quick reply to absorb a second tap during navigation.
            val timeout = 400L
            val deadline = now + timeout
            backDeadline = deadline
            val expires = System.currentTimeMillis() + timeout
            view.evaluateJavascript("""
                (() => {
                  if (document.hidden || Date.now() >= $expires) return null;
                  return window.BurnoutPlatform?.androidBack?.();
                })()
            """.trimIndent()) { reply ->
                // Only an explicit, current root response may background this task.
                if (reply == "false" && page === view && backDeadline == deadline &&
                    SystemClock.elapsedRealtime() < deadline && hasWindowFocus()) {
                    moveTaskToBack(true)
                }
            }
        }
    }

    // AndroidX dispatches newest first. Tauri disables Wry's handler but adds
    // its own during plugin setup. Reclaim priority after setup and on return
    // from other activities, including the system share sheet.
    private fun installBackHandler() {
        back.remove()
        onBackPressedDispatcher.addCallback(this, back)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        val style = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT)
        enableEdgeToEdge(statusBarStyle = style, navigationBarStyle = style)
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 30) {
            window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING)
        }
        installBackHandler()
    }

    override fun onResume() {
        super.onResume()
        installBackHandler()
    }

    override fun onPause() {
        backDeadline = 0L
        super.onPause()
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        page = webView
        installBackHandler()
        webView.setBackgroundColor(getColor(R.color.ground))
        webView.addJavascriptInterface(object {
            @JavascriptInterface
            fun darkSurface(dark: Boolean, night: Boolean) {
                runOnUiThread {
                    val ground = if (night) Color.rgb(20, 18, 16) else Color.WHITE
                    window.setBackgroundDrawable(ColorDrawable(ground))
                    webView.setBackgroundColor(ground)
                    val controller = WindowCompat.getInsetsController(window, webView)
                    controller.isAppearanceLightStatusBars = !dark
                    controller.isAppearanceLightNavigationBars = !dark
                }
            }
        }, "BurnoutBars")
        fun update(insets: WindowInsetsCompat) {
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
            if (safe == bars && keyboard == ime) return
            safe = bars
            keyboard = ime
            applyInsets(webView)
        }
        var animating = false
        if (Build.VERSION.SDK_INT >= 30) {
            ViewCompat.setWindowInsetsAnimationCallback(webView, object :
                WindowInsetsAnimationCompat.Callback(DISPATCH_MODE_STOP) {
                override fun onPrepare(animation: WindowInsetsAnimationCompat) {
                    if (animation.typeMask and WindowInsetsCompat.Type.ime() != 0) animating = true
                }
                override fun onProgress(insets: WindowInsetsCompat, running: MutableList<WindowInsetsAnimationCompat>): WindowInsetsCompat {
                    update(insets)
                    return WindowInsetsCompat.CONSUMED
                }
                override fun onEnd(animation: WindowInsetsAnimationCompat) {
                    if (animation.typeMask and WindowInsetsCompat.Type.ime() != 0) {
                        animating = false
                        ViewCompat.requestApplyInsets(webView)
                    }
                }
            })
        }
        ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
            if (!animating) update(insets)
            // CSS handles both bars and IME. Don't let Chromium resize again.
            WindowInsetsCompat.CONSUMED
        }
        webView.post { ViewCompat.requestApplyInsets(webView) }
    }

    override fun onWebViewHistoryChanged(webView: WebView) {
        super.onWebViewHistoryChanged(webView)
        applyInsets(webView)
    }

    private fun applyInsets(view: WebView) {
        val d = resources.displayMetrics.density
        view.evaluateJavascript("""
            (() => {
              function install() {
                const css = document.documentElement.style;
                css.setProperty('--safe-top', '${safe.top / d}px');
                css.setProperty('--safe-bottom', '${if (keyboard > 0) 0f else safe.bottom / d}px');
                css.setProperty('--keyboard', '${keyboard / d}px');
                css.setProperty('--safe-left', '${safe.left / d}px');
                css.setProperty('--safe-right', '${safe.right / d}px');
                if (window.burnoutBarObserver) return;
                let last;
                function update() {
                  const {bars, theme} = document.documentElement.dataset;
                  const night = theme ? theme === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
                  const dark = bars ? bars === 'dark' : night;
                  const tone = (dark ? 2 : 0) + (night ? 1 : 0);
                  if (last !== tone) {
                    last = tone;
                    window.BurnoutBars.darkSurface(dark, night);
                  }
                }
                const observer = window.burnoutBarObserver = new MutationObserver(update);
                observer.observe(document.documentElement, {attributes:true, attributeFilter:['data-bars','data-theme']});
                update();
              }
              if (document.body) install();
              else document.addEventListener('DOMContentLoaded', install, {once:true});
            })()
        """.trimIndent(), null)
    }
}
