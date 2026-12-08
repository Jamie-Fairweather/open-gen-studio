---
name: Open Gen Studio
description: Darkroom console for local image generation — near-black stage, acid lime signal.
colors:
  acid-lime: "#d4ff00"
  acid-lime-foreground: "#121212"
  void-black: "#0b0b0d"
  stage-ink: "#141416"
  popover-ink: "#121214"
  rail-ink: "#18181b"
  paper-white: "#f4f4f5"
  zinc-mute: "#a1a1aa"
  hairline: "rgba(255, 255, 255, 0.08)"
  input-wash: "rgba(255, 255, 255, 0.10)"
  accent-wash: "rgba(255, 255, 255, 0.05)"
  destructive: "#fc414a"
  destructive-solid: "#e40014"
  success: "#00bc7d"
  warning: "#fe9a00"
  info: "#2b7fff"
typography:
  display:
    fontFamily: "Outfit, ui-sans-serif, system-ui, sans-serif"
    fontSize: "1.25rem"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "-0.025em"
  headline:
    fontFamily: "Outfit, ui-sans-serif, system-ui, sans-serif"
    fontSize: "1.125rem"
    fontWeight: 600
    lineHeight: 1.3
    letterSpacing: "-0.025em"
  title:
    fontFamily: "Outfit, ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 500
    lineHeight: 1.4
    letterSpacing: "normal"
  body:
    fontFamily: "Outfit, ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "normal"
  label:
    fontFamily: "Outfit, ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.6875rem"
    fontWeight: 500
    lineHeight: 1.3
    letterSpacing: "0.06em"
  mono:
    fontFamily: "Geist Mono, ui-monospace, monospace"
    fontSize: "0.75rem"
    fontWeight: 400
    lineHeight: 1.4
    letterSpacing: "normal"
rounded:
  sm: "6px"
  md: "8px"
  lg: "10px"
  xl: "14px"
  "2xl": "18px"
  "3xl": "22px"
  full: "9999px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "24px"
  "2xl": "32px"
components:
  button-primary:
    backgroundColor: "{colors.acid-lime}"
    textColor: "{colors.acid-lime-foreground}"
    rounded: "{rounded.lg}"
    padding: "0 12px"
    height: "32px"
    typography: "{typography.title}"
  button-primary-hover:
    backgroundColor: "color-mix(in srgb, #d4ff00 90%, transparent)"
    textColor: "{colors.acid-lime-foreground}"
  button-outline:
    backgroundColor: "{colors.input-wash}"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.lg}"
    padding: "0 12px"
    height: "32px"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.lg}"
    padding: "0 12px"
    height: "32px"
  input-default:
    backgroundColor: "{colors.input-wash}"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.lg}"
    padding: "0 12px"
    height: "30px"
  card-surface:
    backgroundColor: "{colors.stage-ink}"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.xl}"
  titlebar:
    backgroundColor: "{colors.popover-ink}"
    textColor: "{colors.zinc-mute}"
    height: "40px"
  nav-tab:
    backgroundColor: "transparent"
    textColor: "{colors.zinc-mute}"
    padding: "4px 10px"
    typography: "{typography.body}"
  side-rail:
    backgroundColor: "{colors.popover-ink}"
    textColor: "{colors.paper-white}"
  prompt-card:
    backgroundColor: "{colors.stage-ink}"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.3xl}"
  floating-chip:
    backgroundColor: "rgba(255, 255, 255, 0.06)"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.full}"
    height: "28px"
  chip-selected:
    backgroundColor: "transparent"
    textColor: "{colors.paper-white}"
    rounded: "{rounded.lg}"
---

# Design System: Open Gen Studio

## Overview

**Creative North Star: "The Darkroom Console"**

Open Gen Studio is a calm near-black creative console. The generated image is the subject; chrome recedes into a slim full-width titlebar and soft tonal rails. Acid lime is the expose/ready signal — Generate, Save, selection borders, status dots — never wallpaper.

Personality is calm, precise, and image-first. Controls feel refined and restrained (coss / new-york density), with rare high-voltage CTAs. Depth comes mostly from tonal steps (void → stage → popover), not heavy shadows. The app is dark only: there is no light theme and no theme toggle.

This file describes the shipped UI. When it and the code disagree, the code in `frontend/` is right and this file gets fixed.

Confirmed visual rejections: neon cyberpunk overload; purple AI-SaaS gradients; dense Comfy/node-graph chrome; terminal green-on-black hacker UI.

**Key Characteristics:**

- Dark-first void stage with soft card tonal lifts
- Acid lime used sparingly as the ready/expose signal
- Full-width frameless titlebar that doubles as the app nav
- Image-centered studio: Advanced rail · Stage · Gallery rail, with a floating prompt card
- Outfit geometric sans + Geist Mono for code/IDs
- Uppercase page titles; small uppercase tracked labels for form and list sections

## Colors

A near-black neutral field with one electric accent and quiet semantic status colors.

### Primary

- **Acid Lime** (`#d4ff00`): Primary actions (Generate, Save blueprint), focus ring, active tab underline, gallery selection border, status dots, brand icon tint. Rarity is the point.
- **Acid Lime Foreground** (`#121212`): Text/icons on primary fills for contrast.

### Neutral

- **Void Black** (`#0b0b0d`): App background / stage floor.
- **Stage Ink** (`#141416`): Cards, list rows, the prompt card.
- **Popover Ink** (`#121214`): Titlebar, side rails, the job queue strip, dialogs, menus, popovers — one step off the stage.
- **Rail Ink** (`#18181b`): Muted wells, inset panels, secondary surfaces.
- **Paper White** (`#f4f4f5`): Primary text on dark.
- **Zinc Mute** (`#a1a1aa`): Secondary labels, helper copy, inactive tabs. Fade it no lower than 80% (`text-muted-foreground/80`) for text, placeholders included; below that it drops under WCAG AA 4.5:1 on our surfaces (`frontend/app/contrast.test.ts` checks).
- **Hairline** (`rgba(255,255,255,0.08)`): Default borders and dividers.
- **Input Wash** (`rgba(255,255,255,0.10)`): Field and outline-control fills in dark.
- **Accent Wash** (`rgba(255,255,255,0.05)`): Ghost/hover washes.

### Semantic

- **Destructive** (Tailwind red-500 mixed with 10% white): Errors, cancel emphasis, missing-field warnings.
- **Destructive Solid** (red-600, `bg-destructive-solid`): The fill behind white text on destructive buttons and badges. The text red is too light for white on it (about 3.5:1).
- **Success** (emerald-500; text in emerald-400): Ready / installed status.
- **Warning** (amber-500; text in amber-400): Caution states, license badges that limit commercial use.
- **Info** (blue-500; text in blue-400): Informational accents.

The semantic colors come from Tailwind 4's palette, which is defined in OKLCH; the hex values in the front matter are close sRGB equivalents for reference. The tokens in `globals.css` are the source.

### Dark only

`frontend/app/layout.tsx` puts `dark` on `<html>` for good; the tokens above are the `.dark` block of `frontend/app/globals.css`. Its `:root` (light) values are the coss defaults, kept so the primitives build, and are never shown. There is no theme toggle and none is planned: design every surface for dark.

The one color outside the tokens is the Windows red (`#e81123`) behind the titlebar's Close button on hover, matching the OS caption buttons.

Everything else takes a token class, never Tailwind's palette (`white`, `black`, `zinc`, `amber`, …) or a hex value. Use the semantic token when one fits (`bg-accent`, `bg-secondary`, `border-border`, `text-warning`, `text-success-foreground`); a light wash or line over the stage is `foreground/N`, a dark scrim over a picture is `background/N`. The native window (`backend/tauri.conf.json`, `backgroundColor`) is Void Black, the same as `--background`, so nothing flashes while the page loads. `frontend/app/visual-consistency.test.ts` checks all three.

### Named Rules

**The Exposure Rule.** Acid lime occupies a small fraction of any screen — CTAs, selection, and live status only. If the UI starts to glow, pull it back.

**The Void Floor Rule.** New surfaces sit on Void Black or a single tonal step up (Stage / Rail / Popover). Do not introduce unrelated gray families.

## Typography

**Display / Heading Font:** Outfit (ui-sans-serif fallback)  
**Body Font:** Outfit  
**Mono Font:** Geist Mono (ui-monospace fallback)

**Character:** Geometric, modern, product-calm. Outfit carries UI and titles; mono is reserved for IDs, paths, seeds, and code-like values.

### Hierarchy

- **Display** (600, 1.125rem → 1.25rem at `md`, tight tracking, uppercase): Utility page titles in the `StudioPanelHeader` (DOWNLOADS, CREATOR, TOOLS, SETTINGS). The empty Image stage uses a larger uppercase heading.
- **Headline** (600, ~1.125rem): Dialog titles and the larger card heads.
- **Title** (500–600, 0.875rem, sentence case): Rail titles (Advanced, Gallery • 24), section titles inside rails (Sampling, Refine, More), the active nav tab, button text.
- **Body** (400, 0.875rem): Prompt text, descriptions, list primary lines, inactive nav tabs.
- **Label** (500, 11px / `text-2xs`, `tracking-label` 0.06em, uppercase, Zinc Mute): Eyebrows on Creator form sections, first-run steps and tables, and (in Geist Mono) the Downloads and History list groups and the image viewer's info panel (Prompt, Negative). Always `SectionLabel` (`frontend/components/shell/section-label.tsx`), never hand-written classes.
- **Mono** (400, 0.75rem): Seeds, filenames, URLs, recipe IDs.

Below `text-xs` there are two named steps (`frontend/app/globals.css`): `text-2xs` (11px) for labels, meta lines and mono facts, and `text-3xs` (10px) for badges over a picture, tiny counters and the Advanced rail's field labels. No one-off sizes (`text-[11px]`) or letter-spacing (`tracking-[0.08em]`).

### Named Rules

**The Label Stamp Rule.** Form and list sections on full-page surfaces (Creator, first-run, Downloads, History), and the image viewer's info panel, take small uppercase tracked labels in Zinc Mute — not oversized title case banners. Rail and panel titles in the studio stay sentence case at Title size.

**The Mono Lane Rule.** Geist Mono is for machine-readable values only; never for marketing headlines.

## Layout

Desktop studio, full-bleed void, framed by the titlebar on top and the job queue strip at the bottom.

- **Titlebar** (`frontend/components/shell/titlebar.tsx`): full width, 40px (`--titlebar-height`), Popover Ink with a hairline bottom border. Three columns: brand mark + name and the Studio | Chat toggle (left, then a drag region), nav (center), drag region + window buttons (right: Fullscreen, Minimize, Maximize, Close). The app draws its own frame, so these replace the OS ones.
- **Image workspace:** Advanced rail (left) · centered stage · Gallery rail (right). Rails slide in over the edges with handles, and the stage insets so the image is never covered. The prompt card floats at the bottom of the stage; Generate sits inside it.
- **Chat workspace:** chat list (left) · conversation and composer (centre). No Gallery rail: a Gallery button pinned under the chat list opens the full-screen gallery. The conversation and the list scroll with the app's themed ScrollArea, not the browser's scrollbar.
- **Full-screen gallery** (`frontend/components/workspace/fullscreen-gallery.tsx`): the expand button in the Gallery rail's title, Chat's Gallery button (or Ctrl+Shift+G) opens the gallery over the whole studio, below the titlebar so the window can still be moved. It has the rail's search, filters, Select mode and tile menu, plus a tile size slider and a grid that fits as many columns as the window holds. Actions that hand a picture to the studio (Vary, Edit, Inpaint, reuse…) close it; Esc closes it too.
- **Utility pages** (Tools, Creator, Downloads, Settings): a `StudioPanelHeader` with the uppercase page title, then a centered single column.
- **Job queue strip:** a 40px Popover Ink strip at the bottom with job chips, pause/cancel and expand.
- Density: compact coss controls (sm heights ~28–32px); comfortable gaps between sections (~16–24px).
- Responsive: rails stay behind their handles until opened; nav tabs scroll horizontally inside the titlebar's center column.

### Named Rules

**The Stage Center Rule.** On Image (and future media) surfaces, the artwork owns the center; chrome and controls orbit it.

**The Chat Reads Like a Chat Rule.** Chat is the simple, conversational mode, so it doesn't follow the Stage Center Rule. Your messages are bubbles on the right; replies sit on the left, a short line of text over the picture. A reply's picture is modest (at most 480 px wide and 45% of the window's height, its shape kept), so a message, its reply and the composer fit on one screen; clicking it opens the viewer. Actions stay small: an Edit pill on the picture (on hover or keyboard focus) and one row of icon buttons with a ⋯ menu under it. Chat never shows how the agent worked (Blueprint, settings, prompts, reasoning); that is what Image mode is for.

## Elevation & Depth

Hybrid: **tonal layering first**, soft shadows second. Surfaces are mostly flat at rest. The titlebar and job queue strip are flat: a tonal step and a hairline. Things that float over the image (side rails, the prompt card, the lightbox toolbar) take a deep shadow so they read as above the stage. Controls use hairline borders and tiny inset highlights (coss before-shadows), not stacked material cards.

### Shadow Vocabulary

- **Floating over the stage** (`shadow-2xl`): Side rails and the prompt card; the lightbox controls use `shadow-lg` + backdrop blur.
- **Control inset** (1px light/dark edge via before-pseudo): Buttons, inputs, selects at rest.
- **Overlay lift** (`shadow-lg/5`): Dialogs, menus, popovers.
- **Selection** (1–2px Acid Lime border): Gallery active thumb — not a drop shadow.

### Named Rules

**The Flat-By-Default Rule.** Prefer a tonal step or hairline over a new shadow. Shadows mark things floating over the stage or overlays, not every panel.

## Shapes

Base radius token `--radius: 0.625rem` (10px) → lg controls; sm/md for compact icon buttons; xl/2xl for dialogs and large cards; 3xl for the prompt card; full for controls floating over the image, badges, status dots, progress tracks and the active-tab underline.

Borders are soft hairlines on dark (`white/8`). Forms and lists favor gently rounded rectangles — no sharp editorial zero-radius.

### Named Rules

**The Pill Floats.** Full rounding marks controls that float over the image: the prompt card's chips (Blueprint, size, batch count, Prompts, Styles, Image to Prompt, Enhance) and its Generate button, the variations toggle, and the lightbox toolbar. Add badges, status dots and progress tracks. Buttons in rails, panels, dialogs and forms stay `rounded-lg`.

## Components

### Buttons

Refined, restrained; primary is the bright exception.

- **Shape:** Gently curved (`rounded-lg` / 10px); icon-xs/sm may use `rounded-md`. Controls floating over the image are pills (The Pill Floats).
- **Primary:** Acid Lime fill, near-black text, light primary-tinted shadow; hover to ~90% opacity.
- **Outline / Secondary:** Input-wash fill, hairline border, Paper White text.
- **Ghost:** Transparent; Accent Wash on hover.
- **Focus:** Ring in Acid Lime (`ring` = primary), offset against background.
- **Destructive:** Red fill (Destructive Solid, white text) or destructive-outline for dangerous secondary actions.
- **Disabled with a reason:** wrap the button in `WithTooltip` with the reason ("Downloading — see Downloads"). It stays hoverable and focusable (`aria-disabled`) so the tooltip still shows; clicks do nothing.
- **Over a gallery tile:** opaque Popover Ink chips (`rounded-md`), not lime; Delete stays a destructive fill. See Gallery tiles below.

### Inputs / Fields

- **Style:** Rounded-lg, Input Wash fill, hairline border, soft inset edge.
- **Focus:** Border + 3px ring using Acid Lime / ring token.
- **Error:** Destructive border/ring mix; helper text in destructive foreground.
- **Mono content:** Seeds, IDs, and URLs may render in Geist Mono inside otherwise Outfit UI.

### Cards / Containers

- **Corner Style:** xl for large panels; lg for nested wells.
- **Background:** Stage Ink on Void Black; Popover Ink for overlays.
- **Border:** Hairline; avoid double-boxing.
- **Internal Padding:** sm–lg rhythm (8–16px). In rails, sections are coss `Frame`s with sentence-case titles; on full pages, sections take label stamps.
- **Setup option cards** (`frontend/components/shell/first-run/option-card.tsx`): a hairline `rounded-lg` card per choice with a selection mark (empty ring, or a filled lime tick when picked) and, when picked, an Acid Lime border on a faint lime wash, so the pick never rests on colour alone.
- **Start-mode cards** (`frontend/components/shell/first-run/start-mode-step.tsx`, the "How do you want to start?" setup step): two `rounded-xl` cards side by side (stacked on a narrow window), Chat first and picked until the user picks. Each has a drawn mock-up of its mode on top (`mode-illustrations.tsx`: flat inline SVG in theme tokens only — Background, Popover Ink, Muted, Border and one Acid Lime accent — never a screenshot), then the selection mark, the mode's name and one line on what it's for. They are one radio group (arrow keys move the pick); the drawings are hidden from screen readers because the name and line say it all.

### Navigation

- Lives in the titlebar's center column (`frontend/components/studio/studio-chrome.tsx`); the brand mark (lime-tinted icon) + name sits at the titlebar's left end.
- **Mode toggle** (`frontend/components/studio/mode-toggle.tsx`): a small `Studio | Chat` segmented control right after the name, built on coss Tabs (default variant). The track is the Muted well; the current mode sits on a raised Background/Input pill with Paper White text, the other stays Zinc Mute, so the pick reads by fill and weight, never colour alone. Arrow keys move between the two, Enter or Space switches. It shows the mode of the current page; Downloads and Settings belong to both modes and keep the one you came from. Only while Chat mode is switched on.
- **Studio mode** nav: media tabs (Image, Video, Audio) are text links. Inactive: Zinc Mute; hover → Paper White; active: Paper White + a 2px Acid Lime underline bar. After a hairline divider, Tools, Creator, Downloads and Settings are ghost icon buttons with tooltips; the active one gets the Accent Wash fill. There is no Chat tab: the toggle is the way in.
- **Chat mode** nav: a Chat text link styled like Image (active on `/chat`, opens the last thread), a hairline divider, then only the icons both modes share (Downloads, Settings); no Studio tabs. It is the way back to the chat from Downloads or Settings, which keep Chat mode. Clicking the selected toggle segment on those pages goes back too (Studio to the last Studio page).
- Live activity: Acid Lime status dot on the Downloads icon while a download runs.

### Chips / Status

- **Ready:** Success green text/badge.
- **Working / transferring:** Muted copy + progress track.
- **Selected gallery thumb:** Acid Lime border; unselected stay quiet.

### Gallery tiles

Square tiles (`rounded-lg`, Rail Ink behind the picture) in the Gallery rail's two-column grid and the full-screen grid (`frontend/components/workspace/gallery-panel.tsx`).

- **At rest:** the picture only, plus a filled Warning-amber star (top right) on a favourite. No captions or other badges.
- **On hover, keyboard focus or while its menu is open:** three small buttons fade in: Favourite (top right, a Popover Ink chip), and at the bottom right Delete (Destructive Solid) and ⋯ More (a Popover Ink chip). The picture stays clickable.
- **Menu:** ⋯ More, a right-click or Shift+F10 opens one menu with every other action, grouped Create (Vary, Edit, Inpaint, Upscale or refine, Remove background, Use as control image), Prompt (Reuse prompt, Reuse all settings, Image to Prompt) and File (Copy, Save as…, Show in Explorer), then Delete. An action the image's Blueprint can't do stays in the menu, disabled, with the reason under it.
- **Selected** (on stage): a 2px Acid Lime border. **Picked** (Select mode): a lime ring, a light scrim, and a filled lime check circle top-left; the empty circle only shows while Select mode is on.
- **Live tile:** the image being made, with a small lime LIVE stamp.

### Signature: Studio Stage

Media workspace with centered artwork, a floating prompt card (Blueprint chip, size, batch count, Prompts, Styles, Image to Prompt, Enhance, Generate), the Advanced rail (Sampling, Refine, LoRAs, More) and the Gallery rail. Preserve image primacy and lime-only CTA emphasis when extending.

### Signature: Titlebar

The app's frame and nav in one 40px Popover Ink bar: brand and the Studio | Chat toggle left, tabs centered, window buttons right, the rest a drag region. Keep it flat and full width; put new top-level destinations in its nav rather than adding a second bar.

## Do's and Don'ts

### Do:

- **Do** keep Acid Lime rare — primary actions, selection, and live status only (The Exposure Rule).
- **Do** build on Void → Stage → Popover tonal steps before adding shadows.
- **Do** center media on Image/Video/Audio surfaces; let chrome orbit the stage.
- **Do** use Outfit for UI and Geist Mono for machine values.
- **Do** stamp form and list sections on full pages with small uppercase tracked labels; keep rail and panel titles sentence case.
- **Do** reuse coss control density (compact heights, soft inset edges, lime focus rings).

### Don't:

- **Don't** wash large regions in lime or add neon glow stacks.
- **Don't** introduce purple/indigo “AI product” gradients or glassmorphism for its own sake.
- **Don't** recreate Comfy node-graph visual language inside the studio.
- **Don't** make every control a pill; reserve full rounding for controls floating over the image, badges, dots and progress tracks.
- **Don't** add a light theme or theme toggle without an explicit redesign; the app is dark only.
- **Don't** fabricate brand illustrations or marketing chrome that fight the darkroom calm.
