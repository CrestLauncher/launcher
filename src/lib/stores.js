// Global reactive stores: router, console, toasts, settings, accounts, launch state.
// Svelte 5 runes-based stores.

import { writable, derived } from "svelte/store";
import { getSettings, setSettings, listAccounts } from "./api.js";

// ---------------- Router ----------------
export const page = writable("play"); // play | skins | servers | mods

export function goto(p) {
  page.set(p);
}

// ---------------- Console column ----------------
// Shown/hidden with the Console tool button; persisted as keepConsoleOpen.
export const consoleOpen = writable(true);
let initialized = false;
consoleOpen.subscribe((v) => {
  // The first fire is the default (or the value restored from settings);
  // only real user toggles are persisted.
  if (!initialized) { initialized = true; return; }
  setSettings({ keepConsoleOpen: v }).catch(() => {});
});
export function toggleConsole() {
  consoleOpen.update((v) => !v);
}
/** Restore from settings without re-persisting. */
export function restoreConsoleOpen(v) {
  if (typeof v === "boolean") consoleOpen.set(v);
}

// ---------------- Console ----------------
export const consoleLines = writable([]);
export const progress = writable({ value: 0, note: "" });
export const launchState = writable("ready"); // ready | working | running | error
// Granular stage text shown on the launch button while "working"
// (e.g. "Installing performance mods…", "Downloading Java 25…").
export const launchStatus = writable("");
// Self-updater dialog: { active, phase, value(0..100) }.
export const updateState = writable({ active: false, phase: "", value: 0 });

const MAX_CONSOLE_LINES = 800;
let lineSeq = 0;
let consoleBuffer = [];
let flushRaf = 0;

// Normalize a log line for duplicate detection without altering what is displayed.
// Strips a leading Minecraft log timestamp (e.g. "[19:24:56] ") and trims whitespace
// so identical spam messages emitted across consecutive seconds still collapse.
function normalizeConsoleKey(message) {
  const s = typeof message === "string" ? message : String(message ?? "");
  return s.replace(/^\[\d{2}:\d{2}:\d{2}\]\s*/, "").trim();
}

function flushConsole() {
  flushRaf = 0;
  consoleLines.set(consoleBuffer.slice());
}

export function clearConsole() {
  if (flushRaf && typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(flushRaf);
    flushRaf = 0;
  }
  consoleBuffer = [];
  consoleLines.set([]);
}

export function pushLine(kind, message, ts) {
  const key = normalizeConsoleKey(message);
  const last = consoleBuffer[consoleBuffer.length - 1];
  if (last && last.kind === kind && last.key === key) {
    consoleBuffer[consoleBuffer.length - 1] = {
      ...last,
      count: last.count + 1,
      ts: ts || last.ts,
    };
  } else {
    consoleBuffer.push({ id: ++lineSeq, kind, message, key, ts, count: 1 });
    if (consoleBuffer.length > MAX_CONSOLE_LINES) {
      consoleBuffer.splice(0, consoleBuffer.length - MAX_CONSOLE_LINES);
    }
  }
  if (typeof requestAnimationFrame === "function") {
    if (!flushRaf) flushRaf = requestAnimationFrame(flushConsole);
  } else {
    flushConsole();
  }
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
  const s = await getSettings();
  settings.set(s);
  return s;
}
export async function patchSettings(patch) {
  const s = await setSettings(patch);
  settings.set(s);
  return s;
}

// ---------------- Accounts ----------------
export const accounts = writable([]);
export const activeAccountId = writable(null); // set on select; backend "used" tracks it
export async function refreshAccounts() {
  const list = await listAccounts();
  accounts.set(list);
  // account.html: an account is always selected (chip shows its name, avatar
  // shows its skin; "Guest" only when the list is empty).
  activeAccountId.update((cur) => {
    if (cur != null && list.some((a) => a.id === cur)) return cur;
    return list.length ? list[0].id : null;
  });
  return list;
}

// ---------------- Recents / news ----------------
export const news = writable(null);
export const recent = writable([]);

// ---------------- Selected version (persisted in settings) ----------------
export const selectedVersion = writable("1.21.5");
export const selectedLoader = writable("Crest");
export const selectedAddon = writable("fabric");

// Display name for a modloader addon id, or null for base/vanilla.
export function addonDisplay(id) {
  switch (id) {
    case "fabric":
      return "Fabric";
    case "forge":
      return "Forge";
    case "neoforge":
      return "NeoForge";
    default:
      return null;
  }
}

// e.g. "Crest · Fabric", "Vanilla · NeoForge"; just "Crest"/"Vanilla"
// when no modloader addon is selected (base/vanilla).
export const profileSummary = derived(
  [selectedLoader, selectedAddon],
  ([$l, $a]) => {
    const name = addonDisplay($a);
    return name ? `${$l} · ${name}` : $l;
  }
);
