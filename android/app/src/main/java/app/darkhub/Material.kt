// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
package app.darkhub

import android.content.Context
import android.os.Build

/**
 * Material 3 colour roles and Liquid Glass / AMOLED Glass styling for DarkHub on Android.
 * Supports DarkHub Red or Material You wallpaper accents across AMOLED, AMOLED Glass,
 * Liquid Glass, and Midnight themes.
 */
class Material(
    context: Context,
    colors: String = "red",
    val theme: String = "amoled-glass",
    val fastMode: Boolean = true,
) {
    val roles: Map<String, String>
    val isGlass: Boolean = theme == "liquid-glass" || theme == "amoled-glass"
    val isAmoledGlass: Boolean = theme == "amoled-glass"
    val isLiquidGlass: Boolean = theme == "liquid-glass"

    init {
        val surfaceBg = when (theme) {
            "liquid-glass" -> "#070A12"
            "midnight" -> "#05090C"
            "obsidian" -> "#090612"
            "nordic" -> "#080E17"
            "forest" -> "#050E0A"
            "espresso" -> "#0E0A08"
            else -> "#000000"
        }
        val accentOverride = when (colors) {
            "teal" -> mapOf(
                "primary" to "#00C49A", "on-primary" to "#002B21",
                "primary-container" to "#004D3C", "on-primary-container" to "#A3FFE5",
                "secondary-container" to "#0D2B25", "on-secondary-container" to "#C5F5E8",
            )
            "violet" -> mapOf(
                "primary" to "#A98BFF", "on-primary" to "#1F0D4A",
                "primary-container" to "#3B2475", "on-primary-container" to "#E9DDFF",
                "secondary-container" to "#261A42", "on-secondary-container" to "#DFD4FF",
            )
            else -> null
        }
        val wallpaper = colors == "wallpaper"
        val baseRoles = if (wallpaper && Build.VERSION.SDK_INT >= 31) {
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
        } else if (isLiquidGlass) {
            mapOf(
                "primary" to "#FF5A63", "on-primary" to "#3B0007", "primary-container" to "#5A1019", "on-primary-container" to "#FFDADB",
                "secondary-container" to "#26324A", "on-secondary-container" to "#E8F0FF",
                "surface-low" to "#0E1320", "surface-container" to "#131A2B", "surface-high" to "#1B2438", "surface-highest" to "#25314B",
                "on-surface" to "#F2F6FC", "on-surface-variant" to "#A3B1C9", "outline" to "#74829C", "outline-variant" to "#2D3A54",
                "inverse-surface" to "#F2F6FC", "inverse-on-surface" to "#121826",
            )
        } else if (theme == "obsidian") {
            mapOf(
                "primary" to "#A98BFF", "on-primary" to "#1E0C47", "primary-container" to "#39226E", "on-primary-container" to "#EBDFFF",
                "secondary-container" to "#23193A", "on-secondary-container" to "#E1D5FF",
                "surface-low" to "#110C1E", "surface-container" to "#171128", "surface-high" to "#211936", "surface-highest" to "#2C2246",
                "on-surface" to "#F4F1FC", "on-surface-variant" to "#A99EC4", "outline" to "#7B6F99", "outline-variant" to "#33294F",
                "inverse-surface" to "#F4F1FC", "inverse-on-surface" to "#130D22",
            )
        } else if (theme == "nordic") {
            mapOf(
                "primary" to "#58B8F0", "on-primary" to "#052236", "primary-container" to "#123D59", "on-primary-container" to "#D4F0FF",
                "secondary-container" to "#18293A", "on-secondary-container" to "#CBE4F6",
                "surface-low" to "#0E1724", "surface-container" to "#142031", "surface-high" to "#1C2C42", "surface-highest" to "#253954",
                "on-surface" to "#EDF4FC", "on-surface-variant" to "#99ACC4", "outline" to "#6C829E", "outline-variant" to "#2B3E57",
                "inverse-surface" to "#EDF4FC", "inverse-on-surface" to "#0F1824",
            )
        } else if (theme == "forest") {
            mapOf(
                "primary" to "#27C485", "on-primary" to "#032B1A", "primary-container" to "#0C4D33", "on-primary-container" to "#C5FBE2",
                "secondary-container" to "#142E23", "on-secondary-container" to "#C5EBD9",
                "surface-low" to "#0B1611", "surface-container" to "#102019", "surface-high" to "#182D24", "surface-highest" to "#213C30",
                "on-surface" to "#ECF7F1", "on-surface-variant" to "#94B3A4", "outline" to "#668577", "outline-variant" to "#243E32",
                "inverse-surface" to "#ECF7F1", "inverse-on-surface" to "#0A1711",
            )
        } else if (theme == "espresso") {
            mapOf(
                "primary" to "#F0A458", "on-primary" to "#331A04", "primary-container" to "#5A3310", "on-primary-container" to "#FFE5C8",
                "secondary-container" to "#2E2118", "on-secondary-container" to "#F0DACC",
                "surface-low" to "#16100C", "surface-container" to "#1E1611", "surface-high" to "#291F19", "surface-highest" to "#362921",
                "on-surface" to "#F7EFEA", "on-surface-variant" to "#B8A69B", "outline" to "#8A776C", "outline-variant" to "#403128",
                "inverse-surface" to "#F7EFEA", "inverse-on-surface" to "#17100C",
            )
        } else {
            mapOf(
                "primary" to "#FF5A63", "on-primary" to "#3B0007", "primary-container" to "#5A1019", "on-primary-container" to "#FFDADB",
                "secondary-container" to "#35181C", "on-secondary-container" to "#F5D2D6",
                "surface-low" to "#0D0E11", "surface-container" to "#13151A", "surface-high" to "#1B1E24", "surface-highest" to "#262A33",
                "on-surface" to "#F4F6FA", "on-surface-variant" to "#A7AFB9", "outline" to "#757D8A", "outline-variant" to "#2C303A",
                "inverse-surface" to "#F4F6FA", "inverse-on-surface" to "#181A1F",
            )
        }
        roles = baseRoles + (accentOverride ?: emptyMap()) + mapOf("surface" to surfaceBg, "error" to "#FF6B7A")
    }

    operator fun get(role: String): String = roles[role] ?: "#000000"

    fun color(role: String): Int = android.graphics.Color.parseColor(get(role))

    /** The inbox page's colour roles and glass overrides. */
    fun inboxCss(): String {
        val vars = ":root{" + roles.entries.joinToString("") { "--m-${it.key}:${it.value};" } + "}"
        val segWrap = ".seg{flex-wrap:wrap!important}.seg button{min-width:74px}"
        val modernRound = ".row{border-radius:18px!important;contain:layout style paint}.set,.svc{border-radius:20px!important}.chip{border-radius:18px!important}.tip{border-radius:20px!important}"
        val blur = if (fastMode) "" else "backdrop-filter:blur(22px) saturate(165%);-webkit-backdrop-filter:blur(22px) saturate(165%);"
        val glass = if (isAmoledGlass) """
html,body{background:#000000!important}
.bar,#search{background-color:rgba(18,20,25,.88)!important;border:1px solid rgba(255,255,255,.14)!important;${blur}box-shadow:inset 0 1px 0 rgba(255,255,255,.14)}
.chip{background:rgba(18,20,25,.86)!important;border:1px solid rgba(255,255,255,.13)!important}
.chip.on{background:color-mix(in srgb,var(--m-primary) 26%,rgba(16,18,22,.9))!important;border-color:color-mix(in srgb,var(--m-primary) 55%,rgba(255,255,255,.24))!important;color:#fff!important}
.set,.svc{background:rgba(16,18,22,.88)!important;border:1px solid rgba(255,255,255,.12)!important}
.row.sel{background:rgba(255,255,255,.1)!important;border-radius:18px;box-shadow:inset 0 1px 0 rgba(255,255,255,.18)}
nav{background:rgba(10,11,14,.92)!important;border-top:1px solid rgba(255,255,255,.12)!important;${blur}}
#sheet .panel{background:rgba(12,13,16,.95)!important;border-top:1px solid rgba(255,255,255,.18)!important}
.fab{box-shadow:inset 0 1px 0 rgba(255,255,255,.35),0 8px 24px rgba(0,0,0,.6)!important}
""" else if (isLiquidGlass) """
html,body{background:radial-gradient(120% 75% at 15% 0%,rgba(56,139,255,.16),transparent 54%),linear-gradient(180deg,#080c15 0%,#04060c 100%)!important}
.bar,#search{background-color:rgba(24,33,52,.82)!important;border:1px solid rgba(255,255,255,.16)!important;${blur}}
.chip{background:rgba(24,33,52,.78)!important;border:1px solid rgba(255,255,255,.13)!important}
.chip.on{background:color-mix(in srgb,var(--m-primary) 26%,rgba(28,38,58,.86))!important;border-color:color-mix(in srgb,var(--m-primary) 55%,rgba(255,255,255,.26))!important;color:#fff!important}
.set,.svc{background:rgba(20,28,44,.82)!important;border:1px solid rgba(255,255,255,.14)!important}
.row.sel{background:rgba(120,175,255,.16)!important;border-radius:18px}
nav{background:rgba(14,20,34,.9)!important;border-top:1px solid rgba(255,255,255,.14)!important;${blur}}
#sheet .panel{background:rgba(16,22,36,.95)!important;border-top:1px solid rgba(255,255,255,.18)!important}
.fab{box-shadow:inset 0 1px 0 rgba(255,255,255,.38),0 8px 24px rgba(0,0,0,.45)!important}
""" else ""
        return vars + segWrap + modernRound + glass
    }

    /** The chat page's colours (it's shared with the computer, which names them differently). */
    fun chatVars(): String =
        "--window:${get("surface")};--panel:${get("surface-low")};--surface:${get("surface-high")};--surface-hover:${get("surface-highest")};" +
            "--surface-active:${get("secondary-container")};--outline:${get("outline-variant")};--text:${get("on-surface")};" +
            "--secondary:${get("on-surface-variant")};--dim:${get("outline")};--accent:${get("primary")};--on:${get("on-primary")};" +
            "--danger:${get("error")};--warning:#f5c542;--chat:${get("surface")};--bubble-out:${get("primary-container")};"

    /**
     * The chat page on Android (it's shared with the computer, which keeps its own look): Material 3
     * bars, search, chips, lists, sheets and message box, with nothing to tap smaller than 48 dp.
     */
    fun chatCss(): String = """
html, body { font-family: Roboto, "Google Sans", "Noto Sans", sans-serif, "Noto Color Emoji"; background: ${get("surface")}; }
html { color-scheme: dark; }
* { -webkit-tap-highlight-color: transparent; }
*::-webkit-scrollbar { display: none; }
button, .chat, .fav, .pitem, .archrow { -webkit-user-select: none; user-select: none; }
.iconbtn, #side header .iconbtn { width: 48px; height: 48px; font-size: 24px; color: ${get("on-surface-variant")}; }
.iconbtn svg { width: 24px; height: 24px; }
.iconbtn:hover, .chat:hover, .fav:hover, .pitem:hover, .archrow:hover, .link-btn:hover { background: none; }
.iconbtn:active, .chat:active, .fav:active, .pitem:active, .archrow:active, .link-btn:active, #pop .menu button:active, #pop .emo button:active {
  background: color-mix(in srgb, ${get("on-surface")} 12%, transparent); }
/* Top app bars */
#convo > header, #side > header, #panel > header { min-height: 64px; padding: 8px 4px; gap: 4px; background: ${get("surface")}; border-bottom: none; }
#side > header h2, #panel > header b { font-size: 22px; line-height: 28px; font-weight: 400; padding-left: 4px; }
#panel > header #panelX { order: -1; }
#panel { width: 100%; background: ${get("surface")}; border: none; box-shadow: none; }
#convo > header .av { margin-right: 8px; }
#convo > header .grow { padding-right: 4px; }
#backBtn { margin: 0; }
#title { font-size: 16px; line-height: 22px; font-weight: 500; letter-spacing: .15px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
#typing, #seen, #timerTag { font-size: 12px; line-height: 16px; letter-spacing: .4px; }
#timerTag { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
#find { background: ${get("surface")}; border: none; padding: 0 4px 8px 16px; gap: 0; }
#find input { height: 48px; border-radius: 24px; padding: 0 20px; background: ${get("surface-high")}; font-size: 16px; }
#findCount { padding: 0 4px 0 8px; font-size: 12px; white-space: nowrap; }
/* The account's chat list, like the inbox */
#side, #main { background: ${get("surface")}; }
#search { margin: 0 16px 8px; height: 56px; border-radius: 28px; padding: 0 24px; font-size: 16px; background: ${get("surface-high")}; }
#search::placeholder, #text::placeholder { color: ${get("on-surface-variant")}; }
#filters { gap: 8px; padding: 4px 16px 8px; }
#filters button { position: relative; height: 32px; padding: 0 16px; border-radius: 8px; border: 1px solid ${get("outline-variant")}; background: none; font-size: 14px; font-weight: 500; color: ${get("on-surface-variant")}; overflow: visible; }
#filters button::after { content: ""; position: absolute; inset: -8px 0; }
#filters button.on { background: ${get("secondary-container")}; color: ${get("on-secondary-container")}; border-color: transparent; font-weight: 500; }
#list { padding: 0 0 16px; }
.chat { border-radius: 0; padding: 12px 16px; gap: 16px; min-height: 72px; }
.chat.sel { background: ${get("secondary-container")}; }
.av { flex-basis: 48px; height: 48px; font-weight: 500; }
.name { font-size: 16px; line-height: 24px; font-weight: 400; letter-spacing: .5px; }
.unread .name { font-weight: 600; }
.unread .last { color: ${get("on-surface")}; }
.last { line-height: 20px; margin-top: 0; letter-spacing: .25px; }
.time { font-size: 11px; font-weight: 500; letter-spacing: .5px; color: ${get("on-surface-variant")}; }
.row { align-items: center; }
.chat .icons { font-size: 16px; align-items: center; color: ${get("on-surface-variant")}; }
.chat .star { display: inline-flex; vertical-align: -2px; font-size: 16px; }
.badge { background: ${get("primary")}; color: ${get("on-primary")}; min-width: 20px; height: 20px; border-radius: 10px; font-size: 11px; font-weight: 500; margin-top: 0; }
.badge.muted { background: ${get("surface-highest")}; color: ${get("on-surface-variant")}; }
.archrow { border-radius: 0; min-height: 56px; padding: 0 16px; gap: 16px; color: ${get("on-surface")}; font-weight: 400; font-size: 16px; }
.archrow .ico { width: 24px; height: 24px; margin: 0 12px; color: ${get("on-surface-variant")}; }
/* The open chat */
#msgs { padding: 8px 12px 12px; }
.msg { border-radius: 20px; padding: 8px 12px 7px; background: ${get("surface-high")}; font-size: 16px; }
.msg.me { color: ${get("on-primary-container")}; background: ${get("primary-container")}; }
.msg.me .t, .msg.me .quote { color: color-mix(in srgb, ${get("on-primary-container")} 75%, transparent); }
.msg .t .ico { font-size: 12px; vertical-align: -1px; }
.msg.deleted .body .ico { font-size: 16px; vertical-align: -3px; }
.msg .quote { border-radius: 12px; padding: 8px 12px; }
.day { background: ${get("surface-container")}; border-radius: 8px; font-weight: 500; letter-spacing: .4px; }
.reacts { gap: 6px; }
.reacts span { position: relative; min-height: 28px; display: inline-flex; align-items: center; border-radius: 14px; padding: 0 10px; background: ${get("surface-highest")}; }
.reacts span::after { content: ""; position: absolute; inset: -10px -3px; }
.filecard, .card2 { border-radius: 12px; padding: 12px; }
.filecard { padding-bottom: 4px; }
.filecard .ic { color: ${get("primary")}; line-height: 0; }
.filecard { gap: 4px 12px; }
.filecard .fn { flex: 1 1 calc(100% - 60px); }
.filecard button, .card2 button, .card2 a.btn2, .media-err button { min-height: 48px; min-width: 48px; padding: 0 12px; font-size: 14px; font-weight: 500; border-radius: 24px; display: inline-flex; align-items: center; justify-content: center; }
.filecard button { flex: 0 0 auto; }
.card2 .h .ico, .card2 .q .ico { font-size: 20px; vertical-align: -4px; color: ${get("primary")}; }
.poll .opt { min-height: 48px; margin: 0; gap: 12px; }
.poll .opt input { width: 20px; height: 20px; }
.aud .pbtn { width: 48px; height: 48px; font-size: 26px; background: ${get("primary")}; color: ${get("on-primary")}; }
.vid .play { font-size: 34px; }
#older { min-height: 48px; padding: 0 24px; font-size: 14px; font-weight: 500; }
#down { width: 48px; height: 48px; border-radius: 16px; background: ${get("surface-highest")}; }
/* The message box: one rounded field with emoji and attach inside, and a round button beside it */
#bar { background: ${get("surface")}; padding: 8px 4px 0 12px; gap: 0; }
#bar .q { border-radius: 12px; padding: 8px 12px; background: ${get("surface-container")}; }
#composer { background: ${get("surface")}; padding: 8px; gap: 8px; align-items: flex-end; }
#pill { display: flex; flex: 1; min-width: 0; align-items: flex-end; background: ${get("surface-high")}; border-radius: 28px; padding: 4px; }
#composer.rec #pill { display: none; }
#attach { order: 3; }
#text { background: none; border-radius: 0; padding: 12px 4px; min-height: 48px; font-size: 16px; line-height: 24px; }
#send, #mic { width: 56px; height: 56px; border-radius: 50%; background: ${get("primary")}; color: ${get("on-primary")}; }
#recbar { height: 56px; padding: 0 4px 0 20px; border-radius: 28px; background: ${get("surface-high")}; }
/* Menus and bottom sheets */
#pop { border-radius: 16px; background: ${get("surface-container")}; border: none; box-shadow: 0 4px 12px rgba(0,0,0,.5); padding: 8px 0; min-width: 200px; max-width: calc(100vw - 16px); }
#pop .menu button { min-height: 48px; padding: 0 20px; font-size: 16px; letter-spacing: .25px; border-radius: 0; }
#pop .quick { justify-content: space-between; gap: 0; padding: 0 8px 8px; margin-bottom: 8px; border-color: ${get("outline-variant")}; }
#pop .quick button { width: 48px; height: 48px; border-radius: 50%; font-size: 26px; }
#pop.sheet { left: 0; right: 0; bottom: 0; width: 100%; max-width: 640px; margin: 0 auto; max-height: 80%; overflow-y: auto; border-radius: 28px 28px 0 0; background: ${get("surface-low")};
  padding: 0 0 16px; box-shadow: 0 0 0 200vmax rgba(0,0,0,.5); animation: upsheet .25s cubic-bezier(.2,0,0,1); }
@keyframes upsheet { from { transform: translateY(100%); } }
#pop.sheet::before { content: ""; display: block; width: 32px; height: 4px; border-radius: 2px; background: ${get("on-surface-variant")}; opacity: .4; margin: 16px auto; }
#pop.sheet .menu button { min-height: 56px; padding: 0 24px; }
#pop .mh { padding: 0 24px 12px; font-size: 16px; font-weight: 500; color: ${get("on-surface-variant")}; }
#pop.sheet .fwd, #pop.sheet .qrm { width: auto; padding: 0 24px 8px; }
#pop.sheet input:not([type=checkbox]), #pop.sheet textarea { min-height: 56px; padding: 0 16px; border: 1px solid ${get("outline")}; border-radius: 8px; background: none; font-size: 16px; margin-bottom: 8px; }
#pop.sheet textarea { padding: 14px 16px; }
#pop.sheet .fwd label { min-height: 56px; gap: 16px; font-size: 16px; }
#pop.sheet .fwd .opts { max-height: 44vh; }
#pop .primary, #pop .qrm .go, .primary { min-height: 48px; border-radius: 24px; font-size: 14px; font-weight: 500; letter-spacing: .1px; background: ${get("primary")}; color: ${get("on-primary")}; }
#pop .qrm .go { padding: 0 24px; }
#pop .qri button { min-width: 48px; min-height: 48px; margin: -8px; }
/* The emoji panel, in the keyboard's place */
#pop.sheet:has(.ehead) { height: 400px; display: flex; flex-direction: column; overflow: hidden; }
#pop.keys, #pop.sheet.keys { height: 340px; max-width: none; box-shadow: none; border-radius: 0; background: ${get("surface-container")}; padding: 8px 0 0; }
#pop.keys::before { display: none; }
body.emopen #convo { padding-bottom: 340px; }
#pop .ehead { padding: 0 12px; gap: 4px; }
#pop.sheet .ehead .esearch { min-height: 48px; height: 48px; border: none; border-radius: 24px; padding: 0 20px; background: ${get("surface-highest")}; margin: 0; }
#pop .etone { width: 48px; height: 48px; border-radius: 50%; font-size: 24px; }
#pop .etones { padding: 4px 12px; border: none; }
#pop .etones button { width: 48px; height: 48px; }
#pop .tabs { padding: 4px 8px; display: flex; gap: 0; overflow-x: auto; border: none; margin: 0; flex: 0 0 auto; }
#pop .tabs button { flex: 1 0 40px; width: 40px; height: 48px; font-size: 20px; border-radius: 24px; opacity: .6; }
#pop .tabs button.on { opacity: 1; background: ${get("secondary-container")}; }
#pop .emo { flex: 1; max-height: none; grid-template-columns: repeat(auto-fill, minmax(48px, 1fr)); gap: 0; padding: 0 8px 12px; align-content: start; }
#pop .emo button { width: 100%; height: 48px; font-size: 28px; border-radius: 50%; }
#pop .emo.stk { grid-template-columns: repeat(auto-fill, minmax(80px, 1fr)); }
/* Lists in the full-screen pages: contacts, starred, details… */
#panelBody { padding: 0 0 24px; }
.pitem { padding: 8px 16px; gap: 16px; min-height: 72px; border-radius: 0; align-items: center; }
.pitem .av { flex: 0 0 48px; height: 48px; font-size: 18px; }
.pitem .tx .a { font-size: 16px; line-height: 24px; color: ${get("on-surface")}; }
.pitem .tx .a span + span { font-size: 11px; color: ${get("on-surface-variant")}; }
.pitem .tx .b { color: ${get("on-surface-variant")}; margin: 0; line-height: 20px; }
.psec { margin: 20px 16px 8px; font-size: 14px; font-weight: 500; overflow: visible; }
.rrnote { margin: 8px 16px; font-size: 14px; line-height: 20px; color: ${get("on-surface-variant")}; }
#rrAcct { margin: 8px 16px; padding: 16px; border-radius: 12px; }
#panel select, #panel input { min-height: 56px; font-size: 16px; padding-left: 16px; border-radius: 12px; border: none; background-color: ${get("surface-high")}; }
#panelBody > select, #panelBody > div > select, .rrsel { margin: 0 16px; width: calc(100% - 32px); }
#panelBody > input { margin: 0 16px 8px !important; width: calc(100% - 32px) !important; }
#ctQ, #saq { min-height: 56px !important; border: none !important; border-radius: 28px !important; padding: 0 24px !important; font-size: 16px; background: ${get("surface-high")} !important; }
#sachips { padding: 4px 16px; display: flex; flex-wrap: wrap; gap: 8px; }
#sachips button { position: relative; min-height: 32px; padding: 0 12px; border-radius: 8px; font-size: 14px; border: 1px solid ${get("outline-variant")}; background: none; }
#sachips button::after { content: ""; position: absolute; inset: -4px 0; }
.sahelp { padding: 8px 16px; }
#panelBody > div:has(> #ctQ) { padding: 0 16px 8px !important; }
.ctbar { padding: 0 8px 8px 16px; }
.ctbar button { background: none; color: ${get("primary")}; min-height: 48px; font-weight: 500; }
.bfgo, #backfill button, #elsewhere button, .rrbtn { min-height: 48px; border-radius: 24px; font-weight: 500; }
.bfgo { margin: 8px 16px; padding: 0 24px; }
.rrbtn { padding: 0 16px; }
/* Linking */
#link { display: block; overflow-y: auto; padding: 72px 24px 32px; background: ${get("surface")}; }
#linkBack { position: absolute; top: 8px; left: 4px; }
.card { display: block; background: none; border: none; border-radius: 0; padding: 0; max-width: 520px; margin: 0 auto; }
.card h1 { font-size: 28px; line-height: 36px; font-weight: 400; }
.card .sub { font-size: 16px; color: ${get("on-surface-variant")}; margin-bottom: 16px; }
.card li { font-size: 16px; min-height: 48px; margin: 4px 0; gap: 16px; align-items: center; color: ${get("on-surface-variant")}; }
.card li b { color: ${get("on-surface")}; font-weight: 500; }
.card li::before { flex: 0 0 32px; height: 32px; background: ${get("secondary-container")}; color: ${get("on-secondary-container")}; font-weight: 500; }
#err:empty { display: none; }
.qrbox { align-items: stretch; margin-top: 24px; gap: 8px; }
#qr { margin: 0 auto; }
#phoneForm { width: 100%; gap: 0; }
#phoneForm input { height: 56px; border-radius: 4px 4px 0 0; border: none; border-bottom: 1px solid ${get("outline")}; background: ${get("surface-highest")}; padding: 0 16px; font-size: 16px; }
#phoneForm input:focus { border-bottom: 2px solid ${get("primary")}; }
.phint { font-size: 12px; line-height: 16px; letter-spacing: .4px; color: ${get("on-surface-variant")}; padding: 4px 16px 24px; }
#code { width: 100%; background: ${get("surface-high")}; border-radius: 28px; font-size: 32px; }
.note { max-width: none; font-size: 14px; line-height: 20px; color: ${get("on-surface-variant")}; }
.link-btn { min-height: 48px; border-radius: 24px; font-size: 14px; font-weight: 500; color: ${get("primary")}; }
/* Snackbar, above the message box */
#toast { left: 16px; right: 16px; bottom: 84px; transform: translateY(16px); padding: 14px 16px; background: ${get("inverse-surface")}; color: ${get("inverse-on-surface")}; border-radius: 4px; font-size: 14px; line-height: 20px; z-index: 45; }
#toast.show { transform: none; }
/* Full-screen pictures & modern rounded bubbles */
#viewer .top button { min-width: 48px; min-height: 48px; }
.msg { border-radius: 20px !important; contain: layout style paint; }
.msg .pic { border-radius: 16px !important; }
.msg .quote { border-radius: 12px !important; }
#pill { border-radius: 26px !important; }
.chat { border-radius: 18px !important; }
#toast { border-radius: 16px !important; }
""" + (if (isAmoledGlass) """
html, body, #side, #main { background: #000000 !important; }
#convo > header, #side > header, #panel > header, #composer { background: rgba(10, 11, 14, .88) !important; ${if (fastMode) "" else "backdrop-filter: blur(22px) saturate(165%); -webkit-backdrop-filter: blur(22px) saturate(165%);"} border-color: rgba(255, 255, 255, .12) !important; }
#convo > header { border-bottom: 1px solid rgba(255, 255, 255, .11) !important; }
#pill { background: rgba(20, 22, 28, .88) !important; border: 1px solid rgba(255, 255, 255, .14) !important; }
.msg { background: rgba(18, 20, 25, .9) !important; border: 1px solid rgba(255, 255, 255, .12) !important; }
.msg.me { background: color-mix(in srgb, var(--accent) 26%, rgba(12, 13, 16, .92)) !important; border-color: color-mix(in srgb, var(--accent) 44%, rgba(255, 255, 255, .2)) !important; }
#pop, #pop.sheet { background: rgba(12, 13, 16, .94) !important; border: 1px solid rgba(255, 255, 255, .16) !important; border-radius: 22px !important; }
""" else if (isLiquidGlass) """
html, body, #side, #main { background: radial-gradient(120% 75% at 15% 0%, rgba(56, 139, 255, .16), transparent 54%), linear-gradient(180deg, #080c15 0%, #04060c 100%) !important; }
#convo > header, #side > header, #panel > header, #composer { background: rgba(14, 20, 34, .86) !important; ${if (fastMode) "" else "backdrop-filter: blur(24px) saturate(180%); -webkit-backdrop-filter: blur(24px) saturate(180%);"} }
#convo > header { border-bottom: 1px solid rgba(255, 255, 255, .13) !important; }
#pill { background: rgba(24, 33, 52, .84) !important; border: 1px solid rgba(255, 255, 255, .16) !important; }
.msg { background: rgba(24, 33, 52, .88) !important; border: 1px solid rgba(255, 255, 255, .12) !important; }
.msg.me { background: color-mix(in srgb, var(--accent) 28%, rgba(16, 26, 42, .88)) !important; border-color: color-mix(in srgb, var(--accent) 44%, rgba(255, 255, 255, .22)) !important; }
#pop, #pop.sheet { background: rgba(16, 22, 36, .94) !important; border: 1px solid rgba(255, 255, 255, .18) !important; border-radius: 22px !important; }
""" else "")
}
