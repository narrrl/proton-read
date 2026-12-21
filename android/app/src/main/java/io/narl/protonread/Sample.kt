package io.narl.protonread

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.graphics.Typeface
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import kotlin.random.Random

internal const val SAMPLE = "Glass Harbor · Sample"

// Original miniature comic. Use the same CBZ importer and chapter boundaries as real books.
internal fun makeSample(cache: File, add: (String, File) -> Unit) {
    val captions = listOf(
        "Glass Harbor",
        "For six years the beacon stayed dark.",
        "Then, one winter night, the sea answered.",
        "One flash. Then two.",
        "The lighthouse keeper knew the code.",
        "It was her own name.",
        "She lit the lamp.",
        "And a second shore appeared."
    )
    val paper = Color.rgb(255, 242, 205)
    val ink = Color.rgb(13, 22, 52)
    val brush = Paint(Paint.ANTI_ALIAS_FLAG)
    fun page(n: Int, zip: ZipOutputStream) {
        val bitmap = Bitmap.createBitmap(900, 1350, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            fun shape(color: Int, vararg points: Int) {
                val path = Path()
                path.moveTo(points[0].toFloat(), points[1].toFloat())
                for (i in 2 until points.size step 2) path.lineTo(points[i].toFloat(), points[i+1].toFloat())
                path.close()
                brush.color = color
                canvas.drawPath(path, brush)
            }
            val horizon = if (n == 0) 895 else 710 + (n % 3) * 80
            val h = horizon.toFloat()
            val random = Random(42 + n)
            val sky = if (n < 6) Color.rgb(52, 48, 119) else Color.rgb(163, 72, 101)
            val glow = if (n in 1..5) Color.rgb(85, 172, 190) else Color.rgb(250, 137, 101)
            brush.shader = LinearGradient(0f, 0f, 0f, h, sky, glow, Shader.TileMode.CLAMP)
            canvas.drawRect(0f, 0f, 900f, h, brush)
            brush.shader = null
            brush.color = paper
            repeat(140) { canvas.drawCircle(random.nextFloat()*900, random.nextFloat()*h, random.nextFloat()*2.2f, brush) }
            val moon = if (n == 0) 590f else 740f - 74*n
            canvas.drawCircle(moon, h-264, if (n == 0) 189f else 120f, brush)
            shape(Color.rgb(59, 67, 117), 0,horizon-125, 165,horizon-83, 354,horizon-160,
                480,horizon-61, 765,horizon-108, 900,horizon-215, 900,horizon, 0,horizon)
            brush.color = ink
            canvas.drawRect(0f,h,900f,1350f,brush)
            repeat(550) {
                val y = h + random.nextFloat()*(1350-h)
                val x = random.nextFloat()*900
                brush.color = if (kotlin.math.abs(x-moon)<random.nextFloat()*125) paper else glow
                brush.alpha = random.nextInt(45,180)
                brush.strokeWidth = 1.5f + (y-h)/145
                canvas.drawLine(x,y,x+random.nextFloat()*58,y,brush)
            }
            val x = if (n % 2 == 0) 193 else 710
            val top = horizon - if (n == 5) 500 else 305
            if (n == 0 || n >= 6) {
                shape(0x55ffedab,x,top,900,top-155,900,top+45)
            }
            shape(ink,x-63,horizon+65,x-32,top,x+32,top,x+63,horizon+65)
            shape(ink,x-52,top-30,x,top-82,x+52,top-30,x+42,top+25,x-42,top+25)
            brush.color = if (n == 0 || n >= 6) paper else sky
            canvas.drawRect(x-30f,top-24f,x+30f,top+8f,brush)
            shape(ink,0,1240,x-186,horizon+44,x-13,horizon-35,x+100,horizon+10,900,1235,900,1350,0,1350)
            if (n in 2..5 || n == 7) {
                brush.color = paper
                repeat(if (n == 2) 1 else if (n == 7) 18 else 2) {
                    canvas.drawCircle(if (n == 7) 25f+it*48 else 420f+it*60,h-12f,7f,brush)
                }
            }
            brush.color = paper
            brush.typeface = Typeface.create("serif", Typeface.BOLD)
            brush.textSize = if (n == 0) 102f else 36f
            canvas.drawText(captions[n], 50f, if (n == 0) 179f else 1240f, brush)
            brush.typeface = Typeface.create("sans-serif", Typeface.NORMAL)
            brush.textSize = 27f
            val hint = when(n) {
                0 -> "Swipe right or tap the left edge to begin"
                1 -> "Double-tap to zoom. Double-tap again to fit."
                2 -> "Tap the center to hide the controls"
                3 -> "Bookmark this page to find it again"
                7 -> "The end"
                else -> "Glass Harbor"
            }
            canvas.drawText(hint, 50f, 1300f, brush)
            canvas.drawText((n+1).toString(),820f,1300f,brush)
            check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, zip))
        } finally { bitmap.recycle() }
    }
    for ((name, pages) in listOf("Glass Harbor v01.cbz" to 0..4, "Glass Harbor c003.cbz" to 5..7)) {
        val file = File.createTempFile("sample-", ".cbz", cache)
        try {
            ZipOutputStream(file.outputStream().buffered()).use { zip ->
                for (i in pages) {
                    val chapter = when (i) { in 0..2 -> 1; in 3..4 -> 2; else -> 3 }
                    zip.putNextEntry(ZipEntry("c${chapter} p${i}.png"))
                    page(i, zip)
                    zip.closeEntry()
                }
            }
            add(name, file)
        } finally { file.delete() }
    }
}
