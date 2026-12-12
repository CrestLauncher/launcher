# Changes — launcher aligned 1:1 with launcher-ui-html

## Shell (all pages)
- Brand logo is now the reference 40x40 crescent path (inline SVG).
- Nav shows the per-page icon set from the mockups (Play/Versions/Skins/Servers
  on play; Play/Mods/Skins/Servers on skins/mods/servers pages).
- User chip is a real button that opens the Accounts drawer; shows the selected
  account (skin-based avatar, .long style + ellipsis for long names), Guest
  fallback with the reference guest avatar.
- GitHub buttons open https://github.com/corecommit (mockup URL).
- Console tool focuses/scrolls the console panel (was a buggy page-switcher).
- Window grid per page: console column 400px (servers gap 18px), skins side
  350px, mods side 330px; side panels are window grid areas like the mockups.
- Hero art replaced with the exact reference image (was a different picture).
- Progress bar removed; progress now logs "[PROGRESS] n" console lines like the
  mockup console.

## Play page (main.html + version.html)
- Launch button: status text matches the mockups (READY TO LAUNCH /
  LAUNCHING... / GAME RUNNING / ERROR — SEE CONSOLE); id="launch-status".
- Version picker 1:1: loader button with moon/grass icons, per-loader search
  placeholder ("Search your Crest versions..."), Close/Back buttons, majors
  grid with reference art, sub carousel (side/mid, arrows, ghost cells,
  keyboard Left/Right), detail view with the reference "Tricky Trials" text.
- Addons per loader exactly as version.html: Crest -> base(stone)+fabric
  (default fabric); Vanilla -> vanilla(grass)+fabric_off+forge(anvil)+
  neoforge (default vanilla).
- SELECT VERSION -> "SELECTED" + green .done, closes after 450ms, persists
  selection in settings.
- Keyboard: Escape goes back, ArrowDown on the launch button opens the picker;
  outside click closes the loader menu.
- Changelog/news text verbatim from the mockups (incl. <b> badge note);
  note renders before the changes list like settings/main mockups.
- Console log prefixes are "[Crest Launcher JAR]" / "[GAME]" like the mockup.

## Skins page
- Pager uses the reference 16-viewBox chevrons; heading is 28px centered
  ("Skins"), Select -> Selected flow unchanged (applies skin for real).

## Servers page
- Mode menu Cracked/No Cracked/All, reference pager chevrons, two-line card
  meta (name + description) like server.html; join stores players/latency
  info in recents.

## Mods page
- Sort by / View dropdowns now actually work (Relevance/Downloads/Follows/
  Recently updated/Newest; 10/20/40) — styled like the server.html menu.
- Facet groups mirror modpage.html (6 game versions, 3 loaders, 6 categories,
  Client/Server); Categories also get include/exclude marks; install action
  placed so the card geometry stays 1:1.

## Settings modal
- Search dims tabs without hits, filters rows, auto-switches to the first tab
  with hits, shows "No settings match your search." — exactly like
  settings.html. All five panels stay in the DOM (active gets .on).
- Escape closes dropdowns then the modal; Clear Cache swaps its label to
  "Cache cleared" for 1.4s; Reset to defaults calls a new backend
  reset_settings command (the old path silently did nothing).
- Slider outputs use the mockup position formula; track fill via --p.
- Java options are the mockup labels ("Auto Detect (JAVA 21)", ...).
- Folder Browse buttons use the system opener plugin (openPath).

## Accounts drawer
- Reference sizes/typography; dates formatted d/m/yyyy h:mm<AM|PM> with small
  meridiem; Microsoft accounts labelled "Authenticated" like account.html.
- Deleting the selected account falls back to Guest on the chip; newest
  accounts first (insert at 0) like the mockup list order; an account is
  always selected on load.
- Drawer focus management (focus drawer on open, chip on close, Escape).
- Guest + selected-account avatars extracted from the mockups.

## Backend
- settings: new reset_settings command (registered in lib.rs).
- mods: search limit parameter; get_facets returns the mockup lists.
- servers: add_recent_server stores players + tags.
- accounts: "Authenticated" kind, newest-first ordering.
- events: progress() also logs a "[PROGRESS] n" console line.
- launch/versions: console prefixes "[Crest Launcher JAR]"; game output
  prefixed "[GAME]".
