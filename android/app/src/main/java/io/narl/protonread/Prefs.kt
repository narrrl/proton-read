package io.narl.protonread

import android.content.Context
import io.narl.protonread.ui.theme.ThemeMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The colour behind a page. Independent of the app theme. */
internal enum class Paper(val label: String, val argb: Long, val dark: Boolean) {
    Black("Black", 0xFF000000, true),
    Charcoal("Charcoal", 0xFF1C1A22, true),
    Warm("Warm paper", 0xFFF4ECD8, false),
    White("White", 0xFFFFFFFF, false),
}

/** One or two pages at a time. Auto shows two on a wide landscape window. */
internal enum class Spread(val label: String) { Auto("Auto"), Single("Single"), Double("Double") }

/** How a page turn looks. The system's reduced motion setting also means None. */
internal enum class Turn(val label: String) { Slide("Slide"), None("None") }

internal data class Settings(
    val theme: ThemeMode = ThemeMode.Dark,
    val paper: Paper = Paper.Black,
    val spread: Spread = Spread.Auto,
    /** Left and right thirds turn pages. Off: any tap shows the controls, swipes still turn. */
    val tapZones: Boolean = true,
    val keepAwake: Boolean = true,
    val volumeKeys: Boolean = false,
    /** The direction a series starts in before its first saved page. */
    val defaultRtl: Boolean = true,
    /** Space between pages in long-strip mode, in dp. */
    val stripGap: Int = 0,
    val turn: Turn = Turn.Slide,
    /** Offline copies wait for an unmetered network. */
    val wifiOnly: Boolean = true,
)

/**
 * Device-local reader and appearance settings. Reading position, direction and
 * bookmarks stay in Rust; these only shape how this device draws them.
 */
internal class Prefs(context: Context) {
    private val store = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val current = MutableStateFlow(read())
    val state: StateFlow<Settings> = current.asStateFlow()

    private fun read() = Settings(
        theme = enumOr(store.getString("theme", null), ThemeMode.Dark),
        paper = enumOr(store.getString("paper", null), Paper.Black),
        spread = enumOr(store.getString("spread", null), Spread.Auto),
        tapZones = store.getBoolean("tapZones", true),
        keepAwake = store.getBoolean("keepAwake", true),
        volumeKeys = store.getBoolean("volumeKeys", false),
        defaultRtl = store.getBoolean("defaultRtl", true),
        stripGap = store.getInt("stripGap", 0),
        turn = enumOr(store.getString("turn", null), Turn.Slide),
        wifiOnly = store.getBoolean("wifiOnly", true),
    )

    fun update(change: (Settings) -> Settings) {
        val next = change(current.value)
        store.edit()
            .putString("theme", next.theme.name)
            .putString("paper", next.paper.name)
            .putString("spread", next.spread.name)
            .putBoolean("tapZones", next.tapZones)
            .putBoolean("keepAwake", next.keepAwake)
            .putBoolean("volumeKeys", next.volumeKeys)
            .putBoolean("defaultRtl", next.defaultRtl)
            .putInt("stripGap", next.stripGap)
            .putString("turn", next.turn.name)
            .putBoolean("wifiOnly", next.wifiOnly)
            .apply()
        current.value = next
    }

    /** Long-strip mode, remembered per series. */
    fun strip(series: String) = store.getBoolean("strip:$series", false)
    fun setStrip(series: String, enabled: Boolean) {
        store.edit().putBoolean("strip:$series", enabled).apply()
    }

    private inline fun <reified T : Enum<T>> enumOr(name: String?, fallback: T): T =
        enumValues<T>().firstOrNull { it.name == name } ?: fallback
}
