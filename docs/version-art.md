# Adding version art

The version picker's artwork is **file-convention based** — no code changes
needed. Drop an image into `static/assets/art/versions/` and relaunch:

| Card | File | Examples |
| --- | --- | --- |
| Family (major version) card | `a<family-without-dots>.jpg` | `1.21` → `a121.jpg`, `1.8` → `a18.jpg`, `26` → `a26.jpg` |
| Sub-version (carousel / detail) | `s<version-without-dots>.jpg` | `1.21.5` → `s1215.jpg`, `26.2` → `s262.jpg` |

## Rules

1. Strip the dots from the version: `1.21.4` → `s1214.jpg`.
   Families follow the picker's grouping: `1.x` families keep the second
   number (`1.21`), while the modern year scheme groups under the year
   (`26.1`, `26.1.2`, `26.4` all belong to family `26`).
2. `.jpg` is the convention. If you use `.png`/`.webp`, also add the stem
   (without extension) to the `KNOWN` list in `src/lib/versionArt.js` — the
   webview cannot list files at runtime, so non-`.jpg` files must be declared.
3. Use **700×394 px** and JPEG quality ~80 — the exact size of the
   shipped art and the launcher-ui-html reference. Cards render in a
   **16:9** frame with `object-fit: cover`. Do not ship 1920×1080 files:
   decoding a wall of them made WebKitGTK drop tiles (black cards) while
   scrolling.

## Fallbacks (automatic)

- A **sub-version** without art shows its **family's** art
  (`1.21.6` with no `s1216.jpg` → `a121.jpg`; `26.1.2` with no `s2612.jpg`
  → `a26.jpg`).
- A **family** without art shows the neutral `placeholder.svg` card. Art is
  never borrowed from another version (the old shared rotation made 1.0 show
  1.20.3/1.20.5 art).

So the minimum to make a new major version look right is one family image.

## Keep KNOWN in sync

`KNOWN` in `src/lib/versionArt.js` must list every `.jpg` stem shipped in
`static/assets/art/versions/`. A file that exists but is missing from the
list falls back to the placeholder — that is how 26.2/26.3/26.4 used to show
the wrong art before the fix. When you add an image, add its stem to `KNOWN`
in the same commit. `placeholder.svg` is referenced directly and does not go
in `KNOWN`.

## Where it's used

- `src/lib/pages/PlayPage.svelte` — the version picker (family carousel,
  sub-version carousel, detail card).
- `src/lib/versionArt.js` — the registry itself. Everything else resolves
  through it, so future pages can just call `familyArt()` / `subArt()`.
