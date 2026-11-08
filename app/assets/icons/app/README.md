# Scryne application icon

A copper gear with blue-green verdigris, suspended in a dark crystal ball.
The copper stand distinguishes the silhouette from a gear badge. The palette
comes from Cybergyre's `art/palette.toml` (the approved “polished neon steam”
palette, copied by value so Scryne does not depend on that checkout).

| File | Use |
| --- | --- |
| `scryne.svg` | Native vector interpretation for Linux; transparent, 512-unit viewBox. |
| `scryne.png` | 1024 × 1024 RGBA master for macOS and Windows. |
| `scryne.ico` | Windows export: 16, 20, 24, 32, 40, 48, 64, 128 and 256 px. |

The SVG deliberately simplifies the raster artwork's patina and reflections
for small sizes; it contains vector paths and gradients, no embedded bitmap,
fonts, or external assets. The PNG retains the generated artwork's alpha.

## Palette

| Material | Cybergyre tokens and hex values |
| --- | --- |
| Copper | `copper_glint` #FFC29A, `copper_bright` #F07A42, `copper` #C9572B, `copper_dark` #7E2B18 |
| Patina | `verdigris` #43B3AE, `verdigris_green` #5CC28A, `verdigris_dark` #1E6B66 |
| Glass | `oil_slick` #141826, `void` #0D0221 |
| Light | `lightning` #E4FAFF, `neon_cyan` #00F0FF |

The SVG uses these exact values. The raster artwork uses them as generation
references, with shading and material variation between them.

## Packaging and regeneration

`scripts/linux-install.sh` and `scripts/linux-bundle.sh --install` copy the SVG
to `${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps/scryne.svg`
and write `Icon=scryne`. An uninstalled development desktop entry uses the
absolute path to its adjacent SVG. Available desktop and icon caches are
refreshed after installation.

`scripts/mac-bundle.sh` uses macOS `sips` to generate the ten standard and
Retina iconset images (16 through 1024 px), then `iconutil` to create
`Contents/Resources/Scryne.icns`. `CFBundleIconFile` declares it before the
bundle is signed. `scripts/mac-install.sh` installs that complete bundle.

To regenerate the Windows ICO after replacing the PNG, run
`python3 app/scripts/export-icon.py` from the repository root (requires
Pillow). There is no Windows packaging pipeline yet: a future Windows build
must embed the ICO as an executable icon resource, or use it as a shortcut's
icon. Merely copying it next to an EXE does not embed it.

## Artwork provenance and prompt

Created using the built-in image generation tool, then resized to 1024 px
and exported to ICO with Pillow. The SVG is a hand-authored vector companion.
Generation prompt:

> Use case: logo-brand. Asset type: production desktop application icon for Scryne, square 1024x1024 PNG with transparent background. Primary request: one copper gear with verdigris floating inside a crystal ball. Style: polished, bold, sculptural vector-like app icon, restrained dimensional gradients, crisp silhouette; simple enough to recognize at 32px. Composition: centered, nearly front-on, large round dark translucent crystal orb occupying most of canvas, one large unmistakable eight-tooth copper gear inside with a circular open center, a low simple copper pedestal underneath. Entire icon fits inside 8% padding; no enclosing rounded-square tile. Broad patches of blue-green verdigris on a few gear teeth, clear copper majority. Crystal has a thin luminous teal rim and one broad pale curved reflection on its upper left; keep gear clearly visible. Materials: warm copper, blue-green patina, dark glass. Color palette from Cybergyre: copper #C9572B, copper bright #F07A42, glint #FFC29A, copper dark #7E2B18; patina #43B3AE and #5CC28A, deep patina #1E6B66; glass interior #141826 and #0D0221; highlight #E4FAFF, tiny cyan #00F0FF accents. Avoid text, letters, stars, moons, runes, extra gears, filigree, noise, tiny ornament, photographic environment, cast shadow outside object. Transparent pixels outside the icon.
