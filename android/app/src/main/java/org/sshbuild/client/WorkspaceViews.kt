package org.sshbuild.client

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.InputFilter
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

internal fun Context.color(id: Int) = getColor(id)
internal fun Context.dp(value: Int) = (value * resources.displayMetrics.density + .5f).toInt()
internal fun Context.column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
internal fun Context.row() = LinearLayout(this).apply {
    orientation = LinearLayout.HORIZONTAL
    gravity = Gravity.CENTER_VERTICAL
}
internal fun Context.weight(start: Int = 0) = LinearLayout.LayoutParams(0, -2, 1f).apply { marginStart = dp(start) }
internal fun Context.below(top: Int) = LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(top) }
internal fun Context.centeredBelow(top: Int) = LinearLayout.LayoutParams(-2, -2).apply { topMargin = dp(top) }
internal fun Context.spaced() = below(8)

internal fun Context.label(content: String, size: Float, ink: Int = R.color.on_surface, strong: Boolean = false) =
    TextView(this).apply {
        text = content
        textSize = size
        setTextColor(color(ink))
        if (strong) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }

internal fun TextView.singleLine(truncate: TextUtils.TruncateAt) {
    maxLines = 1
    ellipsize = truncate
}

internal fun Context.mark(content: String) = label(content, 19f, R.color.on_primary_container).apply {
    typeface = Typeface.MONOSPACE
    gravity = Gravity.CENTER
    background = shape(R.color.primary_container, 12)
}

internal fun Context.pill(content: String) = label(content, 12f, R.color.on_primary_container, strong = true).apply {
    setPadding(dp(9), dp(5), dp(9), dp(5))
    background = shape(R.color.primary_container, 24)
}

internal fun Context.labeled(title: String, control: View): LinearLayout = column().apply {
    if (control.id == View.NO_ID) control.id = View.generateViewId()
    addView(label(title, 13f, R.color.on_surface_variant, strong = true).apply { labelFor = control.id })
    addView(control, below(6))
}

internal fun Context.scroll(content: View) = ScrollView(this).apply {
    clipToPadding = false
    addView(content, FrameLayout.LayoutParams(-1, -2))
}

internal fun Context.shape(fill: Int, radius: Int, stroke: Int? = null) = GradientDrawable().apply {
    setColor(color(fill))
    cornerRadius = dp(radius).toFloat()
    if (stroke != null) setStroke(dp(1), color(stroke))
}

internal fun Context.ripple(content: android.graphics.drawable.Drawable) =
    RippleDrawable(ColorStateList.valueOf(0x26000000 or (color(R.color.primary) and 0xFFFFFF)), content, null)

internal fun Context.edit(label: String, type: Int, length: Int) = EditText(this).apply {
    hint = label
    id = View.generateViewId()
    isSingleLine = true
    inputType = type
    filters = arrayOf(InputFilter.LengthFilter(length))
    minimumHeight = dp(52)
    setPadding(dp(13), dp(8), dp(13), dp(8))
    textSize = 15f
    setTextColor(color(R.color.on_surface))
    setHintTextColor(color(R.color.on_surface_variant))
    backgroundTintList = null
    background = shape(R.color.surface_high, 12, R.color.outline)
    setOnFocusChangeListener { _, focused ->
        background = shape(R.color.surface_high, 12, if (focused) R.color.primary else R.color.outline)
    }
}

internal fun Context.button(label: String, primary: Boolean = false, action: () -> Unit) = Button(this).apply {
    text = label
    isAllCaps = false
    minHeight = dp(48)
    minWidth = dp(48)
    minimumHeight = dp(48)
    minimumWidth = dp(48)
    textSize = 14f
    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    setPadding(dp(14), dp(6), dp(14), dp(6))
    stateListAnimator = null
    backgroundTintList = null
    val disabled = intArrayOf(-android.R.attr.state_enabled)
    val selected = intArrayOf(android.R.attr.state_selected)
    val textInk = color(if (primary) R.color.on_primary else R.color.on_surface)
    setTextColor(ColorStateList(arrayOf(disabled, selected, intArrayOf()),
        intArrayOf(color(R.color.on_surface_variant), color(R.color.on_primary_container), textInk)))
    val states = android.graphics.drawable.StateListDrawable().apply {
        addState(disabled, shape(R.color.surface_container, 24))
        addState(selected, shape(R.color.primary_container, 24))
        addState(intArrayOf(), shape(if (primary) R.color.primary else R.color.surface_high, 24))
    }
    background = ripple(states)
    setOnClickListener { action() }
}
