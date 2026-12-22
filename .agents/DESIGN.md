---
version: alpha
name: Supabase
description: A burnt orange shadcn/ui theme with a #D24F1E primary, clean white canvas, and developer-friendly warmth.
colors:
  background: "#fcfcfc"
  foreground: "#161616"
  card: "#fcfcfc"
  primary: "#D24F1E"
  primary-foreground: "#E3E8EF"
  secondary: "#fcfcfc"
  secondary-foreground: "#161616"
  muted: "#eeeeee"
  muted-foreground: "#1f1f1f"
  accent: "#eeeeee"
  accent-foreground: "#1f1f1f"
  destructive: "#c83316"
  border: "#dedede"
  input: "#f5f5f5"
  ring: "#D24F1E"
  sidebar: "#fcfcfc"
  sidebar-foreground: "#717171"
  sidebar-primary: "#D24F1E"
  sidebar-accent: "#eeeeee"
  chart-1: "#D24F1E"
  chart-2: "#3981f6"
  chart-3: "#8c5df8"
  chart-4: "#f49f1e"
  chart-5: "#10ba82"
  dark-background: "#121212"
  dark-foreground: "#e4e8ef"
  dark-card: "#181818"
  dark-primary: "#D24F1E"
  dark-secondary: "#242424"
  dark-muted: "#1f1f1f"
  dark-muted-foreground: "#a1a1a1"
  dark-accent: "#2e2e2e"
  dark-border: "#292929"
  dark-sidebar: "#121212"
typography:
  display:
    fontFamily: Inter
    fontSize: 48px
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: -0.02em
  headline-lg:
    fontFamily: Inter
    fontSize: 36px
    fontWeight: 600
    lineHeight: 1.15
    letterSpacing: -0.015em
  headline-md:
    fontFamily: Inter
    fontSize: 24px
    fontWeight: 600
    lineHeight: 1.25
  body-lg:
    fontFamily: Inter
    fontSize: 18px
    fontWeight: 400
    lineHeight: 1.6
  body-md:
    fontFamily: Inter
    fontSize: 16px
    fontWeight: 400
    lineHeight: 1.6
  body-sm:
    fontFamily: Outfit
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.5
  label-md:
    fontFamily: Outfit
    fontSize: 14px
    fontWeight: 500
    lineHeight: 1.4
  mono:
    fontFamily: monospace
    fontSize: 13px
    fontWeight: 400
    lineHeight: 1.5
rounded:
  xs: 2px
  sm: 4px
  md: 6px
  lg: 8px
  xl: 12px
  full: 9999px
spacing:
  xs: 4px
  sm: 8px
  md: 16px
  lg: 24px
  xl: 32px
  "2xl": 48px
  section: 64px
  gutter: 32px
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.primary-foreground}"
    rounded: "{rounded.lg}"
    padding: 12px
  button-secondary:
    backgroundColor: "{colors.secondary}"
    textColor: "{colors.secondary-foreground}"
    rounded: "{rounded.lg}"
    padding: 12px
  button-outline:
    backgroundColor: transparent
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: 12px
  card:
    backgroundColor: "{colors.card}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.xl}"
    padding: 24px
  input:
    backgroundColor: "{colors.input}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.lg}"
    padding: 12px
  sidebar:
    backgroundColor: "{colors.sidebar}"
    textColor: "{colors.sidebar-foreground}"
---

# Supabase

A premade shadcn/ui theme by [tweakcn](https://tweakcn.com). Install tokens with `npx shadcn@latest add @shadcnblocks/theme/supabase`, then keep this DESIGN.md in the project root (or `.agents/`) so coding agents stay on-brand.

## Overview

Supabase feels like a well-organized developer console with clean white surfaces, dark near-black type, and a burnt orange primary (`#D24F1E`). The orange is warm and deliberate, not neon-bright.

The system is **developer-friendly, clean, and gently branded**. It suits database tools, backend platforms, API consoles, developer documentation, and products that bridge technical depth with approachable UX. The neutral canvas lets the orange primary serve as a wayfinding accent without overwhelming dense interfaces.

Emotional targets: capable, approachable, open-source-spirited. Never corporate stiff, never neon flashy, never playful-cute.

## Colors

The palette pairs a **burnt orange primary** with a **nearly achromatic neutral stage**. Orange carries brand identity and positive actions; everything else stays gray.

- **Primary (`#D24F1E`):** Burnt orange for primary buttons, brand moments, and focus rings. `#E3E8EF` is used for button labels.
- **Secondary (`#fcfcfc`):** Near-white. Secondary buttons match the canvas. Borders provide their shape.
- **Muted (`#eeeeee`):** Light gray for quiet chrome. Use it for table headers, skeleton fills, and secondary wells.
- **Foreground (`#161616`):** Near-black ink for body text. It stays dark and legible without being pure black.
- **Background (`#fcfcfc`):** Near-white canvas. It stays clean and neutral.
- **Card (`#fcfcfc`):** Same as background. Cards rely on borders and shadows for elevation, not background contrast.
- **Border (`#dedede`):** Mid-light gray for visible separators. It provides structure without heaviness.
- **Ring (`#D24F1E`):** Orange focus ring that matches the primary color.
- **Destructive (`#c83316`):** Red for errors, distinct from the orange brand palette.

Dark mode shifts to a near-black canvas (`#121212`) while the `#D24F1E` primary stays consistent across themes.

## Typography

**Inter** leads display and reading (`--font-display` / `--font-text`). **Outfit** is the sans UI face (`--font-sans`) for labels and compact chrome. System **monospace** covers code.

- **Display / headlines:** Inter Bold SemiBold with tight tracking. Clear product typography without theatrical display faces.
- **Body:** Inter Regular at 16px with 1.6 line-height. The standard developer-docs reading experience.
- **Labels / UI chrome:** Outfit Medium at 14px. Sentence case throughout.
- **Mono:** System monospace for code blocks, SQL queries, and API references.

Avoid heavy display faces, rounded comic-style fonts, or swapping Inter for a serif. The theme's voice is technical-approachable, not editorial.

## Layout

Use a **clean developer-console rhythm**: 8px base, comfortable density, and logical grouping.

- Prefer a max-width content column (~1200px) with `2rem` horizontal gutters.
- Cards and panels sit on the same-tone background; borders and subtle shadows provide visual separation.
- Marketing pages: product screenshots front-and-center, one headline, one orange CTA.
- App shells: white sidebar with gray text, white content pane. Orange appears only on active nav items and primary CTAs.
- Density: medium-high. Developer tools need information density without claustrophobia.

## Elevation & Depth

Depth is **soft and purposeful**. Shadows at moderate opacity (`0.09` to `0.17`) provide structure without drama.

- Cards use border + subtle shadow together for a clean floating look.
- Prefer tonal layering: gray muted well → white card → orange action.
- Avoid heavy drop-shadows, colored glows, or dramatic multi-layer stacks.
- Dark mode: elevate with slightly lighter card backgrounds and border contrast, not bright borders.

## Shapes

Corner radius is **modest**. Base `--radius` is `0.5rem` (8px).

- Buttons, inputs, and controls: ~8px (`rounded-lg`).
- Cards and large panels: ~12px (`rounded-xl`).
- Pills/avatars: full rounding only for status dots and chip-like elements.
- Keep shapes consistent. Do not mix sharp SQL-terminal edges with rounded marketing panels.

## Components

Built for the shadcn/ui token contract. Prefer semantic tokens (`bg-primary`, `text-muted-foreground`) over raw hex in component code.

- **Primary button:** Burnt orange fill with `#E3E8EF` text. The signature orange CTA, one per view ideally.
- **Secondary button:** White/near-white fill, dark text, border stroke. Quiet companion action.
- **Outline / ghost:** Dark text on transparent; borders use `border`, not the primary orange.
- **Cards:** White surface, gray border, xl radius, comfortable padding (24px).
- **Inputs:** Light gray or white fields, gray borders, orange focus ring. Error borders use destructive red.
- **Sidebar:** White shell, gray labels. Active item gets an orange accent or muted background lift.
- **Charts:** Series order orange → blue → purple → amber → teal. Keep grids in `muted`/`border`.
- **Badges:** Orange or muted fills for positive status; destructive for alerts. Avoid a rainbow of badge colors.

## Do's and Don'ts

**Do**

- Do let burnt orange serve as the sole brand accent for primary buttons and active states.
- Do keep all structural chrome achromatic (white, near-white, gray).
- Do use Outfit for headlines and Inter for everything else.
- Do preserve the 8px radius and moderate shadow language.
- Do ensure dark mode text remains readable on dark backgrounds.

**Don't**

- Don't flood the interface with orange. Keep neutral surfaces quiet.
- Don't introduce secondary brand colors that compete with the orange story.
- Don't warm the backgrounds to cream or parchment. Supabase is cool-neutral.
- Don't use neon-bright orange variants that look unfinished or "terminal-retro."
- Don't mix pill-shaped and square-cornered controls in the same view.
- Don't invent one-off hex values when the existing neutral scale already provides the right tone.
