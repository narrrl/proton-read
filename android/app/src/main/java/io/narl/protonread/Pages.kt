package io.narl.protonread

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import uniffi.read_bridge.Frame
import uniffi.read_bridge.PdfPages
import uniffi.read_bridge.Place
import uniffi.read_bridge.ReadException
import java.io.File
import java.nio.ByteBuffer
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** A decoded page. [frame] keeps the encoded bytes, for a sharper decode on zoom. */
internal data class VisiblePage(val image: ImageBitmap, val frame: Frame, val place: Place) {
    /** Landscape artwork: always shown alone, never paired. */
    val wide get() = image.width > image.height
    val bytes get() = image.width * image.height * 4 + frame.bytes.size
}

/** The most memory one decoded page may take. */
private const val PAGE_BYTES = 48L * 1024 * 1024

/**
 * The size to decode an image at: inside the box, never enlarged, and never
 * over the memory limit. A strip page passes no height.
 */
internal fun fitted(width: Int, height: Int, boxWidth: Int, boxHeight: Int, enlarge: Boolean = false): Pair<Int, Int> {
    var scale = minOf(boxWidth.toDouble() / width, boxHeight.toDouble() / height)
    if (!enlarge) scale = minOf(scale, 1.0)
    val bytes = width * scale * height * scale * 4
    if (bytes > PAGE_BYTES) scale *= sqrt(PAGE_BYTES / bytes)
    return (width * scale).roundToInt().coerceAtLeast(1) to (height * scale).roundToInt().coerceAtLeast(1)
}

/** Draw a page to fit the box. Blocking. */
internal fun Frame.draw(boxWidth: Int, boxHeight: Int): ImageBitmap =
    pdf?.let { PdfDocuments.render(it, index.toInt(), boxWidth, boxHeight) } ?: decode(bytes, boxWidth, boxHeight)

internal fun decode(bytes: ByteArray, boxWidth: Int, boxHeight: Int): ImageBitmap = try {
    ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
        val (w, h) = fitted(info.size.width, info.size.height, boxWidth, boxHeight)
        decoder.setTargetSize(w, h)
        // Tall strips exceed the largest texture; Skia only tiles software bitmaps.
        if (maxOf(w, h) > 4096) decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
        // A truncated page is better than none.
        decoder.setOnPartialImageListener { true }
    }.asImageBitmap()
} catch (_: Exception) {
    throw ReadException.Failed("This page is damaged or in a format Android cannot show.")
}

/**
 * Draws and counts PDF pages. The platform renderer allows one open page per
 * document and is not thread safe, so everything here takes the same lock.
 */
internal object PdfDocuments : PdfPages {
    private var open: Pair<String, PdfRenderer>? = null

    private fun load(path: String): PdfRenderer = try {
        PdfRenderer(ParcelFileDescriptor.open(File(path), ParcelFileDescriptor.MODE_READ_ONLY))
    } catch (_: SecurityException) {
        throw ReadException.Failed("This PDF is locked with a password.")
    } catch (_: Exception) {
        throw ReadException.Failed("This PDF is damaged.")
    }

    override fun count(path: String): UInt = synchronized(this) {
        load(path).use { it.pageCount.toUInt() }
    }

    fun render(path: String, index: Int, boxWidth: Int, boxHeight: Int): ImageBitmap = synchronized(this) {
        val document = open?.takeIf { it.first == path }?.second ?: load(path).also {
            close()
            open = path to it
        }
        try {
            document.openPage(index).use { page ->
                val (w, h) = fitted(page.width, page.height, boxWidth, boxHeight, enlarge = true)
                val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                bitmap.eraseColor(Color.WHITE)
                val scale = Matrix().apply { setScale(w.toFloat() / page.width, h.toFloat() / page.height) }
                page.render(bitmap, null, scale, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                bitmap.asImageBitmap()
            }
        } catch (_: Exception) {
            throw ReadException.Failed("This PDF page is damaged.")
        }
    }

    fun close() = synchronized(this) {
        runCatching { open?.second?.close() }
        open = null
    }
}
