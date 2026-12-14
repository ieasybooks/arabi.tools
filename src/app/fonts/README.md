# Fonts

Topcoat bundles the WOFF2 files declared in `src/app.rs`. The browser loads them from the same origin as the site.

- IBM Plex Sans Arabic in regular, medium and semibold weights is used for controls and Latin headings. See [Plex license](plex/OFL.txt).
- Noto Naskh Arabic UI provides Arabic headings and reading text. The optional FajrReading face is a local 400-weight instance of that font, renamed and extended with a COLR palette for Arabic marks. It changes the color of glyphs without rewriting the underlying text. See [Noto license](noto-naskh-arabic-ui/OFL.txt).
- Aref Ruqaa provides the lettering in the illustrations. See [Ruqaa license](ruqaa/OFL.txt).

The existing image and test fixture generators still use the legacy font files. See `scripts/render-images.mjs` and `tests/fixtures/generate-ocr.mjs`.
