# DroidBridge Brand Guide

## Identity Concept

DroidBridge uses a geometric **arch-and-bus bridge** mark: a curved amber-orange bridge span arching over a grounded transfer rail with a centered active data node, representing direct USB MTP transfers between Android storage and macOS.

The visual language aligns with the RustyFiles add-on ecosystem (`HyperDownload` / `RustyFiles`):
- Minimal geometric mark without text inside the app icon
- Deep charcoal rounded-square macOS tile with subtle top-to-bottom depth and warm ambient glow
- High small-size legibility down to `16 px`

---

## Colour Palette

### Brand & Icon Colours

| Role | Hex | Usage |
| :--- | :--- | :--- |
| Primary Accent (Amber) | `#FF8432` | Bridge span midtone, highlights |
| Highlight Gradient Start | `#FFB470` | Upper arc luminance, active packet node (`#FFB877`) |
| Deep Accent (Burnt Orange) | `#EA580C` / `#C2410C` | Lower arc gradient, transfer rail |
| Tile Top Surface | `#28282C` | Dark charcoal upper tile gradient |
| Tile Base Surface | `#0B0B0D` | Near-black lower tile base |
| Tile Hairline Border | `rgba(255, 255, 255, 0.10)` | Top edge definition on dark wallpapers |

### UI Surface Tokens (RustyFiles Glass Integration)

| Surface / Token | Dark Mode | Light Mode |
| :--- | :--- | :--- |
| Window Glass Wash | `#2020207A` (Blurred) | `#F3F3F388` (Blurred) |
| Floating Browser Card | `#161618CC` | `#FFFFFFD8` |
| Primary Ink | `#FFFFFFF0` | `#000000E6` |
| Secondary Ink | `#FFFFFFB3` | `#0000009E` |
| Interactive Accent (System/Host) | `#60CDFF` (or `look.json`) | `#005FB8` (or `look.json`) |

---

## Typography

- **UI Display & Wordmark**: `SF Pro Display` (`-apple-system`, `BlinkMacSystemFont`), weight `700`, tight tracking (`-0.8` at `38 px`).
- **UI Body & Metadata**: `SF Pro Text` (macOS system UI font via CoreText / `.SystemUIFont`).
- **Monospace Paths & Digests**: `SF Mono` / `Menlo` (`font-variant-numeric: tabular-nums` for byte counters and SHA-256 digests).

---

## Spacing, Safe Area & Sizing

- **App Icon Grid (`1024 × 1024` macOS canvas)**:
  - Rounded-square tile inset: `824 × 824 px` (`100 px` margin per side, corner radius `185 px`).
  - Bridge emblem occupies ~`72%` of the tile width (`~590 px` on `1024 px` grid), keeping `>= 14%` safe padding inside the tile edge.
- **Standalone SVG Canvas (`256 × 256`)**:
  - Tile rect at `(12, 12, 232, 232)`, `rx="52"`.
- **Wordmark Lockup Safe Area**:
  - Maintain clear space equal to half the icon height (`0.5×`) on all sides around `logo-light.svg`, `logo-dark.svg`, and `logo.svg`.
- **Minimum Sizes**:
  - **App / Toolbar Icon (`icon.svg`)**: `16 × 16 px` minimum.
  - **Horizontal Lockup (`logo-*.svg`)**: `160 px` width minimum (use `icon.svg` alone below `160 px`).

---

## Asset Files

| File | Surface |
| :--- | :--- |
| `assets/branding/icon.svg` | Canonical geometric app icon vector |
| `assets/branding/icon.png` | `256 × 256` raster PNG for marketplace/README previews |
| `assets/branding/logo-light.svg` | Horizontal lockup for light backgrounds |
| `assets/branding/logo-dark.svg` | Horizontal lockup for dark backgrounds |
| `assets/branding/logo.svg` | Self-contained dark-pill primary lockup |
| `assets/droidbridge.svg` | Bundle vector source |
| `assets/droidbridge-256.png` | Embedded UI titlebar PNG (`droidbridge-window`) |
