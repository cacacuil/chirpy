---
title: Making a theme
description: Write a JSON palette to colour Chirpy your way.
nav_order: 5
---

## Where themes live

A theme is a small JSON file in the `themes` folder of Chirpy's configuration folder:

| Platform | Themes folder |
| --- | --- |
| Linux | `~/.config/chirpy/themes/` |
| macOS | `~/Library/Application Support/io.github.cacacuil.chirpy/themes/` |
| Windows | `%APPDATA%\cacacuil\chirpy\config\themes\` |

The quickest way there is **Settings → Appearance → Open themes folder**,
which creates the folder if needed. **Settings → Appearance** lists **System**,
**Dark** and **Light**, and then every palette it knows: each file in the
folder under its name (`gruvbox.json` becomes **Gruvbox**), and the built-in
palettes. The built-in palettes are part of Chirpy and are not files in your
folder. To change one, save a file with the colours you want under a name of
your own.

## A first theme

Save this as `themes/gruvbox.json`:

```json
{
  "base": "dark",
  "colors": {
    "window": "#282828",
    "panel": "#1d2021",
    "surface": "#32302f",
    "text": "#ebdbb2",
    "accent": "#b8bb26"
  }
}
```

`base` is `dark` (the default) or `light`. Every colour you leave out comes
from that base, so a theme can be as short as one accent colour. Colours are
`#RRGGBB`, or `#RRGGBBAA` with transparency.

## Colours

| Name | What it colours |
| --- | --- |
| `window` | The window's background |
| `panel` | The sidebar, the chat list and Settings |
| `surface` | Fields, cards, menus, and a row under the pointer |
| `surface_active` | The selected row |
| `outline` | Borders and dividers |
| `text` | Main text, and the fill of the main button |
| `secondary` | Less important text, such as previews and times |
| `accent` | Highlights, switches and your own messages |
| `on_accent` | Text and icons on the accent colour |
| `warning` | Warnings |
| `danger` | Destructive actions and errors |

Chirpy reads only these eleven colours. A file may also set `surface_hover`,
`dim`, `accent_hover`, `overlay`, `shadow`, `chat`, `bubble_in`, `bubble_out`,
`link` and `read`, and it stays valid, but the window does not use them. That
keeps palettes written for Spotifast, and Omarchy's template, working as they
are. If a theme's `secondary` colour is too faint to read on the window, the
panel or a surface, Chirpy moves it toward `text` until it is legible.

## Trying it out

On Linux, Chirpy notices a new or changed file by itself. On macOS and
Windows, run `chirpy reload-themes` after saving; it refreshes the list and
the selected theme without restarting, and never opens a stopped app.

A file with a mistake is skipped, and its reason is in the log. Chirpy keeps
the last palette that worked, so a broken or deleted file never resets your
appearance.

On Omarchy, **System** already uses your current Omarchy colours, and
Chirpy follows each theme change as it happens. Elsewhere, **System** follows
the desktop's light or dark setting.
