---
version: 1.0
name: AniPlayer-design-system
inspired_by:
  - VoltAgent/awesome-design-md (Linear, Raycast, Spotify, Vercel)
description: >
  A content-first, near-black desktop cinema and anime streaming interface built
  for egui/eframe. Combines Linear's disciplined surface ladder and hairline borders,
  Raycast's tactile command-bar chrome and keycaps, and Spotify's immersive media-first
  darkness with circular/pill play anchors and smooth micro-elevation.
---

# AniPlayer Design System (`DESIGN.md`)

## 1. Visual Philosophy
- **Content-First Darkness:** UI chrome recedes into deep charcoal/obsidian surfaces so anime key art, posters, and video playback remain the primary source of color.
- **Disciplined Surface Ladder:** Distinct 4-step elevation (`bg` -> `topbar`/`surface` -> `surface_2` -> `surface_3`) separated by crisp 1px hairlines (`border` / `border_strong`) and subtle top-edge specular highlights.
- **Restrained Chromatic Accent:** One primary accent per theme (`pal.accent`) reserved for active states, primary play CTAs, seekbar progress, and focus rings — never decorative clutter.
- **Tactile Media Controls:** Circular/pill primary play anchors, expanding seekbar (`3px -> 7px`), glassmorphic floating fullscreen OSD, and animated hover/focus transitions (`120ms–160ms`).

## 2. Curated Themes (including `awesome-design-md` presets)
- **Linear (`#08090a` / `#5e6ad2`):** Ultra-deep obsidian canvas, charcoal cards (`#0f1011`), hairline borders (`#23252a`), Linear lavender-indigo accent.
- **Raycast (`#07080a` / `#ff6161`):** Inky near-black command-palette chrome, crisp `#242728` hairlines, signature coral-red accent.
- **Spotify (`#121212` / `#1ed760`):** Cocoon near-black surfaces (`#181818` / `#222222`), iconic Spotify Green play anchor.
- Plus existing themes: `Wallfor`, `WallforContrast`, `WallforLight`, `Cinema`, `Graphite`, `Oled`, `Cyber`, `Matcha`, `Amber`.

## 3. Typography & Hierarchy
- **Primary Sans:** `AdwaitaSans` / `NotoSans` (`Regular`, `Medium`, `SemiBold`, `Bold`) with `NotoSansCJK` fallback for Japanese titles & subtitles.
- **Scale:**
  - Hero Title: `29px` Bold
  - Section Heading: `19.5px` Bold + subtle accent indicator bar & uppercase pill tag
  - Modal Title: `18.5px` Bold
  - Card Title: `12.8px` Bold (2-line clamp with ellipsis)
  - Body / Nav: `13.5px` Medium/Bold
  - Metadata / Captions: `11.2px` Regular (`pal.muted`)
  - Eyebrow / Badges / Keycaps: `9.5px–10.5px` Bold uppercase

## 4. Geometry, Depth & Motion
- **Border Radius:**
  - Badges / Keycaps / Small chips: `5px–6px`
  - Buttons / Nav items / Inputs: `8px–9px`
  - Cards / Posters / Modals: `12px–16px`
  - Primary CTAs / Search Bar / Status Pills / Toast: Full pill (`16px–21px`)
- **Shadows & Specular Edges:**
  - Popups, menus, modals, and floating OSD use soft drop shadows (`rgba(0,0,0,0.45)`, blur `20–24px`).
  - Elevated dark cards and floating panels feature a subtle `1px` top inner specular edge (`rgba(255,255,255,0.06)`).
- **Motion:**
  - Hover/focus animations: `0.12s–0.16s` via `ctx.animate_bool_with_time`.
  - Toast notification: smooth opacity fade + subtle vertical slide-in.
