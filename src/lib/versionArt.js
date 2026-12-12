// Version art registry — convention based, no code changes needed.
//
// HOW TO ADD ART FOR A VERSION
// ----------------------------
// Drop an image into static/assets/art/versions/ following the naming
// convention and you're done — the picker picks it up on next launch:
//
//   Family (major version) card:
//     a<family without dots>.jpg      1.21 -> a121.jpg    26 -> a26.jpg
//
//   Sub-version (carousel + detail card):
//     s<version without dots>.jpg     1.21.5 -> s1215.jpg  26.2 -> s262.jpg
//
//   .jpg is the convention. If you use .png/.webp for a new file, add its
//   stem to the KNOWN list below (the webview cannot stat the filesystem,
//   so non-.jpg files must be listed to resolve).
//
//   Keep files at 700x394 (the reference size): a wall of 1920x1080 JPEGs
//   made WebKitGTK drop tiles (black cards) while decoding/scrolling.
//
// FALLBACKS (automatic, in order)
// -------------------------------
//   sub-version without art  ->  its family's art  ->  placeholder.svg
//   family without art        ->  placeholder.svg
//
// Never borrow another version's art: the old shared rotation (s1203 /
// s1205 / s12111) made 1.0 look like 1.20.3/1.20.5, which is misleading.

const BASE = "/assets/art/versions/";
const PLACEHOLDER = `${BASE}placeholder.svg`;

// Stems shipped with the launcher (all .jpg). Keep in sync with the files
// in static/assets/art/versions/ — a missing stem here means the art file
// sits on disk but every version that should use it gets the placeholder.
const KNOWN = [
  "a112", "a113", "a114", "a115", "a116", "a117", "a118", "a119", "a120", "a121",
  "a18", "a26",
  "s1203", "s1205", "s12111", "s1212", "s1214", "s1215", "s1216", "s1219",
  "s261", "s262", "s263", "s264",
];

const noDots = (v) => String(v).replace(/\./g, "");
const has = (stem) => KNOWN.includes(stem);
const url = (stem) => `${BASE}${stem}.jpg`;

/** "1.21.5" -> "1.21"; "1.21-pre1" -> "1.21"; "26.1.2" -> "26"; "25w14a" -> "25w" (mirrors backend family_of).
 *  parts[0]==="1" is checked first so "1.21" itself stays "1.21" (not "1.2");
 *  modern year ids ("26.1", "26.1.2") all belong to family "26". */
export function familyOfVersion(versionId) {
  const v = String(versionId);
  const parts = v.split(".");
  const lead = (s) => (/^\d+/.exec(s) || [null])[0];
  if (parts[0] === "1" && parts.length > 1) {
    const d = lead(parts[1]);
    return d ? `1.${d}` : v;
  }
  if (/^\d+$/.test(parts[0])) return parts[0];
  if (/^\d{2}w/.test(v)) return v.slice(0, 3);
  return v;
}

/** Art for a family/major card (neutral placeholder when nothing matches). */
export function familyArt(familyId) {
  const stem = "a" + noDots(familyId);
  return has(stem) ? url(stem) : PLACEHOLDER;
}

/** Art for a specific sub-version: its own art, else its family's art. */
export function subArt(versionId, familyId) {
  const stem = "s" + noDots(versionId);
  if (has(stem)) return url(stem);
  const fam = familyId ?? familyOfVersion(versionId);
  const famStem = "a" + noDots(fam);
  return has(famStem) ? url(famStem) : PLACEHOLDER;
}

export { KNOWN, PLACEHOLDER, noDots, has, url };
