package io.narl.protonread

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.core.content.IntentCompat
import io.narl.protonread.ui.ReadApp

class MainActivity : ComponentActivity() {
    private val model: ShelfModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        setContent { ReadApp(model) }
        // Not after a rotation: the files were taken in then.
        if (savedInstanceState == null) receive(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) model.sync()
    }

    /** Files opened with, or shared to, this app. */
    private fun receive(intent: Intent) {
        val files = when (intent.action) {
            Intent.ACTION_VIEW -> listOfNotNull(intent.data)
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE ->
                intent.clipData?.let { clip -> (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri } }
                    ?: listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
            else -> return
        }
        // Only content other apps hand over: a file path could name our own data.
        val content = files.filter { it.scheme == "content" }
        if (content.isNotEmpty()) model.receive(content)
    }

    /**
     * Page turns from hardware keys while a page is open: arrows and page keys
     * always, volume keys when enabled. Arrows follow the page, so in
     * right-to-left reading the left arrow goes forward.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val book = model.book
        if (model.page == null || book == null || model.strip) return super.dispatchKeyEvent(event)
        val forward = when (event.keyCode) {
            KeyEvent.KEYCODE_DPAD_RIGHT -> !book.rtl
            KeyEvent.KEYCODE_DPAD_LEFT -> book.rtl
            KeyEvent.KEYCODE_PAGE_DOWN, KeyEvent.KEYCODE_SPACE -> true
            KeyEvent.KEYCODE_PAGE_UP -> false
            KeyEvent.KEYCODE_VOLUME_DOWN -> if (model.prefs.state.value.volumeKeys) true else null
            KeyEvent.KEYCODE_VOLUME_UP -> if (model.prefs.state.value.volumeKeys) false else null
            else -> null
        } ?: return super.dispatchKeyEvent(event)
        if (event.action == KeyEvent.ACTION_DOWN) model.turns.trySend(forward)
        return true
    }
}
