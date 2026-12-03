// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.content.Context
import android.os.Build

/**
 * Material 3 colour roles for DarkHub's dark, pure-black look. On Android 12 and newer they come
 * from the wallpaper (Material You) unless DarkHub's own green is chosen in Settings; before that
 * always the green.
 */
class Material(context: Context, wallpaper: Boolean = true) {
    val roles: Map<String, String>

    init {
        roles = if (wallpaper && Build.VERSION.SDK_INT >= 31) {
            fun c(id: Int) = String.format("#%06X", 0xFFFFFF and context.getColor(id))
            mapOf(
                "primary" to c(android.R.color.system_accent1_200),
                "on-primary" to c(android.R.color.system_accent1_800),
                "primary-container" to c(android.R.color.system_accent1_700),
                "on-primary-container" to c(android.R.color.system_accent1_100),
                "secondary-container" to c(android.R.color.system_accent2_700),
                "on-secondary-container" to c(android.R.color.system_accent2_100),
                "surface-low" to c(android.R.color.system_neutral1_900),
                "surface-container" to c(android.R.color.system_neutral2_900),
                "surface-high" to c(android.R.color.system_neutral2_800),
                "surface-highest" to c(android.R.color.system_neutral2_700),
                "on-surface" to c(android.R.color.system_neutral1_100),
                "on-surface-variant" to c(android.R.color.system_neutral2_200),
                "outline" to c(android.R.color.system_neutral2_400),
                "outline-variant" to c(android.R.color.system_neutral2_700),
                "inverse-surface" to c(android.R.color.system_neutral1_100),
                "inverse-on-surface" to c(android.R.color.system_neutral1_800),
            )
        } else {
            mapOf(
                "primary" to "#4FDBB1", "on-primary" to "#003827", "primary-container" to "#005139", "on-primary-container" to "#6FF8CB",
                "secondary-container" to "#334B42", "on-secondary-container" to "#CDE9DD",
                "surface-low" to "#0F1512", "surface-container" to "#141B17", "surface-high" to "#1E2621", "surface-highest" to "#29312C",
                "on-surface" to "#DEE4E0", "on-surface-variant" to "#BFC9C3", "outline" to "#89938D", "outline-variant" to "#3F4945",
                "inverse-surface" to "#DEE4E0", "inverse-on-surface" to "#2B322E",
            )
        } + mapOf("surface" to "#000000", "error" to "#F2B8B5")
    }

    operator fun get(role: String): String = roles[role] ?: "#000000"

    fun color(role: String): Int = android.graphics.Color.parseColor(get(role))

    /** The inbox page's colour roles. */
    fun inboxCss(): String = ":root{" + roles.entries.joinToString("") { "--m-${it.key}:${it.value};" } + "}"

    /** The chat page's colours (it's shared with the computer, which names them differently). */
    fun chatVars(): String =
        "--window:#000000;--panel:${get("surface-low")};--surface:${get("surface-high")};--surface-hover:${get("surface-highest")};" +
            "--surface-active:${get("secondary-container")};--outline:${get("outline-variant")};--text:${get("on-surface")};" +
            "--secondary:${get("on-surface-variant")};--dim:${get("outline")};--accent:${get("primary")};--on:${get("on-primary")};" +
            "--danger:${get("error")};--warning:#f5c542;--chat:#000000;--bubble-out:${get("primary-container")};"

    /** Material 3 shapes and type for the chat page on a phone (the computer keeps its own). */
    fun chatCss(): String = """
html, body { font-family: Roboto, "Google Sans", "Noto Sans", sans-serif, "Noto Color Emoji"; }
#convo > header, #side > header { min-height: 64px; background: #000; border-bottom: none; }
#side > header h2 { font-size: 22px; font-weight: 400; }
#title { font-size: 16px; font-weight: 500; letter-spacing: .15px; }
#composer { background: ${get("surface-container")}; padding: 12px; gap: 8px; }
#text { background: ${get("surface-high")}; border-radius: 28px; min-height: 48px; padding: 13px 20px; font-size: 16px; }
#send, #mic { width: 48px; height: 48px; border-radius: 16px; }
.msg { border-radius: 18px; padding: 8px 12px 7px; }
.msg.me { color: ${get("on-primary-container")}; }
.chat { border-radius: 0; padding: 12px 16px; }
.chat.sel { background: ${get("secondary-container")}; }
.badge { background: ${get("primary")}; color: ${get("on-primary")}; }
#pop { border-radius: 16px; background: ${get("surface-container")}; border: none; box-shadow: 0 4px 12px rgba(0,0,0,.5); }
#pop .menu button { height: 48px; padding: 0 16px; font-size: 15px; border-radius: 0; }
#toast { background: ${get("inverse-surface")}; color: ${get("inverse-on-surface")}; border-radius: 4px; }
.day { background: ${get("surface-container")}; border-radius: 8px; }
.card { border-radius: 28px; background: ${get("surface-low")}; border: none; }
"""
}
