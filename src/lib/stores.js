// Global reactive stores: router, console, toasts, settings, accounts, launch state.
// Svelte 5 runes-based stores.

import { writable, derived } from "svelte/store";

// ---------------- Router ----------------
export const page = writable("play"); // play | versions | skins | servers | mods | settings | account

export function goto(p) {
  page.set(p);
}

// ---------------- Console ----------------
export const consoleLines = writable([]);
export const progress = writable({ value: 0, note: "" });
export const launchState = writable("ready"); // ready | working | running | error

export function pushLine(kind, message, ts) {
  consoleLines.update((l) => {
    l.push({ kind, message, ts });
    if (l.length > 800) l.splice(0, l.length - 800);
    return l;
  });
}

export const toasts = writable([]);
let toastSeq = 0;
export function toast(message, kind = "info") {
  const id = ++toastSeq;
  toasts.update((t) => [...t, { id, message, kind }]);
  setTimeout(() => {
    toasts.update((t) => t.filter((x) => x.id !== id));
  }, 4200);
}

// ---------------- Settings ----------------
export const settings = writable(null);
export async function refreshSettings() {
  const { getSettings } = await import("./api.js");
  const s = await getSettings();
  settings.set(s);
  return s;
}
export async function patchSettings(patch) {
  const { setSettings } = await import("./api.js");
  const s = await setSettings(patch);
  settings.set(s);
  return s;
}

// ---------------- Accounts ----------------
export const accounts = writable([]);
export const activeAccountId = writable(null); // set on select; backend "used" tracks it
export async function refreshAccounts() {
  const { listAccounts } = await import("./api.js");
  accounts.set(await listAccounts());
}

// ---------------- Recents / news ----------------
export const news = writable(null);
export const recent = writable([]);

// ---------------- Selected version (persisted in settings) ----------------
export const selectedVersion = writable("1.21.5");
export const selectedLoader = writable("Crest");
export const selectedAddon = writable("fabric");

export const versionSummary = derived(
  [selectedVersion, selectedLoader],
  ([$v, $l]) => `${$l} ${$v}`
);
