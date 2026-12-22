# Violet / Copper vector branding

Proton Read belongs to the same family as Proton Drive for Linux, Proton Stream and Proton Gallery: a frontal object with violet and pink faces, a shallow metallic copper backing and narrow edge highlights. The icons are editable vector artwork with no embedded images or raster effects.

Read's mark is an open book over a lilac and pink page stack, with a copper bookmark ribbon folded over its top edge. The same ribbon marks the current book, chapter and bookmarks in the apps.

## Master artwork

Edit `images/logo.svg`. It uses a 256-unit grid with transparent margins, a `mark` group and linear gradients in user space. The copper backing extends six units up and right. The generator accepts paths, rounded rectangles, circles, strokes and translation. It refuses clip paths and anything else it cannot carry over to Android, rather than change the artwork silently.

Earlier marks are kept in `images/branding-archive/`.

## Regeneration

```sh
python scripts/render-branding.py
python scripts/render-branding.py --check
```

Requires Python 3, librsvg (`rsvg-convert`) and ImageMagick (`magick`). The generator is the same file in all the sibling repositories. Edit the master, not the generated files.

## Outputs

- `images/icon-512.png`, with transparent margins
- The Android adaptive icon's foreground and monochrome layers, on a deep violet plate, and the in-app mark
- The iOS source SVG and an opaque 1024 px icon with the same plate and crop as on Android
