// Version art registry — convention based, no code changes needed.
//
// HOW TO ADD ART FOR A VERSION
// ----------------------------
// Drop an image into static/assets/art/versions/ following the naming
// convention and you're done — the picker picks it up on next launch:
//
//   Family (major version) card:
//     a<family without dots>.jpg      1.21 -> a121.jpg    26.1 -> a261.jpg
//
//   Sub-version (carousel + detail card):
//     s<version without dots>.jpg     1.21.5 -> s1215.jpg  26.1.2 -> s2612.jpg
//
//   .jpg is the convention. If you use .png/.webp for a new file, add its
//   stem to the KNOWN list below (the webview cannot stat the filesystem,
//   so non-.jpg files must be listed to resolve).
//
// FALLBACKS (automatic, in order)
// -------------------------------
//   sub-version without art  ->  its family's art  ->  shared rotation art
//   family without art        ->  shared rotation art (s1203/s1205/s12111)

const BASE = "/assets/art/versions/";

// Stems shipped with the launcher (all .jpg).
const KNOWN = [
  "a112", "a113", "a114", "a115", "a116", "a117", "a118", "a119", "a120", "a121",
  "a18", "a26",
  "s1203", "s1205", "s12111", "s1212", "s1214", "s1215", "s1216", "s1219",
];

const noDots = (v) => String(v).replace(/\./g, "");
const has = (stem) => KNOWN.includes(stem);
const url = (stem) => `${BASE}${stem}.jpg`;

/** "1.21.5" -> "1.21"; "1.21-pre1" -> "1.21"; "26.1.2" -> "26.1"; "25w14a" -> "25w" (mirrors backend family_of). */
export function familyOfVersion(versionId) {
  const v = String(versionId);
  const parts = v.split(".");
  const lead = (s) => (/^\d+/.exec(s) || [null])[0];
  if (parts[0] === "1" && parts.length > 1) {
    const d = lead(parts[1]);
    return d ? `1.${d}` : v;
  }
  if (parts.length >= 2 && /^\d+$/.test(parts[0])) {
    const d = lead(parts[1]);
    return d ? `${parts[0]}.${d}` : v;
  }
  if (/^\d{2}w/.test(v)) return v.slice(0, 3);
  return v;
}

/** Art for a family/major card. Falls back to the shared rotation. */
export function familyArt(familyId, rotationIndex = 0) {
  const stem = "a" + noDots(familyId);
  if (has(stem)) return url(stem);
  return sharedArt(rotationIndex);
}

/** Art for a specific sub-version: its own art, else its family's art. */
export function subArt(versionId, familyId) {
  const stem = "s" + noDots(versionId);
  if (has(stem)) return url(stem);
  const fam = familyId ?? familyOfVersion(versionId);
  const famStem = "a" + noDots(fam);
  if (has(famStem)) return url(famStem);
  return sharedArt(0);
}

/** Shared rotation for anything without dedicated art. */
const SHARED = ["s1203", "s1205", "s12111"];
export function sharedArt(index = 0) {
  const stem = SHARED[((index % SHARED.length) + SHARED.length) % SHARED.length];
  return url(stem);
}

export { KNOWN, noDots, has, url };
