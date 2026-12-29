package dev.spwnd.burnout

import android.graphics.Color
import android.os.Bundle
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

class MainActivity : TauriActivity() {
    private var safe = Insets.NONE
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
        val style = SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        enableEdgeToEdge(statusBarStyle = style, navigationBarStyle = style)
        super.onCreate(savedInstanceState)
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
        webView.setBackgroundColor(Color.rgb(236, 238, 232))
        webView.addJavascriptInterface(object {
            @JavascriptInterface
            fun darkSurface(dark: Boolean) {
                runOnUiThread {
                    val controller = WindowCompat.getInsetsController(window, webView)
                    controller.isAppearanceLightStatusBars = !dark
                    controller.isAppearanceLightNavigationBars = !dark
                }
            }
        }, "BurnoutBars")
        ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
            safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            applyInsets(webView)
            insets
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
                css.setProperty('--safe-bottom', '${safe.bottom / d}px');
                css.setProperty('--safe-left', '${safe.left / d}px');
                css.setProperty('--safe-right', '${safe.right / d}px');
                css.setProperty('--top', 'max(12px, var(--safe-top))');
                css.setProperty('--bottom', 'max(12px, var(--safe-bottom))');
                css.setProperty('--side', 'max(20px, var(--safe-left), var(--safe-right))');
                if (window.burnoutBarObserver) return;
                let last;
                function update() {
                  const dark = !!document.querySelector('.shell.dark');
                  if (last !== dark) {
                    css.backgroundColor = dark ? 'var(--iron)' : 'var(--chalk-2)';
                    window.BurnoutBars.darkSurface(last = dark);
                  }
                }
                const observer = window.burnoutBarObserver = new MutationObserver(update);
                observer.observe(document.body, {childList:true, subtree:true, attributes:true, attributeFilter:['class']});
                update();
              }
              if (document.body) install();
              else document.addEventListener('DOMContentLoaded', install, {once:true});
            })()
        """.trimIndent(), null)
    }
}
