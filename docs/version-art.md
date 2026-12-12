# Adding version art

The version picker's artwork is **file-convention based** — no code changes
needed. Drop an image into `static/assets/art/versions/` and relaunch:

| Card | File | Examples |
| --- | --- | --- |
| Family (major version) card | `a<family-without-dots>.jpg` | `1.21` → `a121.jpg`, `1.8` → `a18.jpg`, `26.1` → `a261.jpg` |
| Sub-version (carousel / detail) | `s<version-without-dots>.jpg` | `1.21.5` → `s1215.jpg`, `26.1.2` → `s2612.jpg` |

## Rules

1. Strip the dots from the version: `1.21.4` → `s1214.jpg`.
2. `.jpg` is the convention. If you use `.png`/`.webp`, also add the stem
   (without extension) to the `KNOWN` list in `src/lib/versionArt.js` — the
   webview cannot list files at runtime, so non-`.jpg` files must be declared.
3. Recommended size: 700×394 px (same as the shipped art), JPEG quality ~80.
   Any size works (cards use `background-size: cover`).

## Fallbacks (automatic)

- A **sub-version** without art shows its **family's** art
  (`1.21.6` with no `s1216.jpg` → `a121.jpg`).
- A **26.x family** without its own `a261.jpg`-style file falls back to the
  **series** image `a26.jpg` (so a brand-new 26.x family still shows series
  art, not the generic shared rotation).
- Any **family** without art (and without a series image) cycles through the
  shared art (`s1203.jpg`, `s1205.jpg`, `s12111.jpg`).

So the minimum to make a new major version look right is one family image.

## Keep KNOWN in sync

`KNOWN` in `src/lib/versionArt.js` must list every stem shipped in
`static/assets/art/versions/`. A file that exists but is missing from the
list silently falls back to other art — that is exactly how 26.2/26.3/26.4
ended up showing 1.20.3 art before the fix. When you add an image, add its
stem to `KNOWN` in the same commit.

## Where it's used

- `src/lib/pages/PlayPage.svelte` — the version picker (family cards,
  sub carousel, detail card).
- `src/lib/versionArt.js` — the registry itself. Everything else resolves
  through it, so future pages can just call `familyArt()` / `subArt()`.
