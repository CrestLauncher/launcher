// Per-version descriptions for the picker detail screen.
//
// The manifest only tells us the version id and release date, so the update
// text lives here. Exact entries cover the recent game drops (and their
// hotfixes); older versions fall back to the description for their family.
// The detail screen prepends the release date, e.g.
//   "Released December 8, 2026. Deep Freeze opens up ice caves..."

import { familyOfVersion } from "./versionArt.js";

const FAMILIES = {
  "26": {
    title: "the 2026 game drops",
    text: "Minecraft's 2026 releases use year-based version numbers and arrive as seasonal game drops. The line began with Tiny Takeover, moved on to Chaos Cubed and Wilderness Bound, and finished the year with Deep Freeze.",
  },
  "1.21": {
    title: "Tricky Trials",
    text: "The Tricky Trials line introduced trial chambers, the breeze and bogged, the mace, wind charges and the crafter. Later game drops in the line added bundles, the pale garden, Spring to Life, Chase the Skies, The Copper Age and Mounts of Mayhem.",
  },
  "1.20": {
    title: "Trails & Tales",
    text: "Trails & Tales added archaeology, the cherry grove, bamboo wood, camels, sniffer, hanging signs and armour trims. It also added chiseled bookshelves, calibrated sculk sensors, suspicious sand and suspicious gravel.",
  },
  "1.19": {
    title: "The Wild",
    text: "The Wild added the deep dark, ancient cities, the warden, the mangrove swamp, mud, frogs, tadpoles, allays and boats with chests. It also added the recovery compass and made the darkness a real threat.",
  },
  "1.18": {
    title: "Caves & Cliffs Part II",
    text: "Caves & Cliffs Part II rebuilt world generation with larger caves, aquifers, lush caves and dripstone caves. It raised the build height, changed ore distribution and reshaped mountain generation.",
  },
  "1.17": {
    title: "Caves & Cliffs Part I",
    text: "Caves & Cliffs Part I added copper, amethyst, deepslate, raw ores, axolotls, glow squid, goats, powder snow and candles. It also added spyglasses, tinted glass and lightning rods.",
  },
  "1.16": {
    title: "the Nether Update",
    text: "The Nether Update transformed the Nether with netherite, ancient debris, piglins, hoglins, striders and new biomes. It also added bastion remnants, ruined portals, soul speed and respawn anchors.",
  },
  "1.15": {
    title: "Buzzy Bees",
    text: "Buzzy Bees added bees, beehives, bee nests, honey blocks, honeycomb and honey bottles. It also focused heavily on performance and bug fixes.",
  },
  "1.14": {
    title: "Village & Pillage",
    text: "Village & Pillage overhauled villages and villagers, adding professions, workstations, raids, pillagers and wandering traders. It also added pandas, bamboo, scaffolding, lanterns, stonecutters and campfires.",
  },
  "1.13": {
    title: "the Update Aquatic",
    text: "The Update Aquatic revamped the oceans with coral reefs, kelp, seagrass, turtles, dolphins, shipwrecks and buried treasure. It added tridents, conduits, bubble columns and the phantom.",
  },
  "1.12": {
    title: "World of Color",
    text: "World of Color added concrete, glazed terracotta, stained glass and new wool colours. It also added parrots, illusioners, advancements, the recipe book and function files.",
  },
  "1.11": {
    title: "Exploration",
    text: "Exploration added woodland mansions, evokers, vindicators, vexes and totems of undying. It also added shulker boxes, llamas, the curse enchantments and observer blocks.",
  },
  "1.10": {
    title: "Frostburn",
    text: "Frostburn added polar bears, husks, strays, magma blocks, structure blocks and the auto-jump option. It also added bone blocks and nether wart blocks.",
  },
  "1.9": {
    title: "the Combat Update",
    text: "The Combat Update added dual wielding, shields, attack cooldowns and the elytra. It also overhauled the End with end cities, chorus fruit, end rods and the dragon fight.",
  },
  "1.8": {
    title: "the Bountiful Update",
    text: "The Bountiful Update added ocean monuments, guardians, rabbits, armour stands, banners, slime blocks and new stone variants. It also overhauled enchanting and repair costs.",
  },
  "1.7": {
    title: "the Update that Changed the World",
    text: "The Update that Changed the World added the mesa, savanna, roofed forest and flower forest biomes, plus stained glass and an overhauled fishing system.",
  },
  "1.6": {
    title: "the Horse Update",
    text: "The Horse Update added horses, leads, carpets, hardened clay and coal blocks. It also added the resource pack system.",
  },
  "1.5": {
    title: "the Redstone Update",
    text: "The Redstone Update added hoppers, droppers, comparators, daylight sensors, weighted pressure plates and quartz. It also changed redstone behaviour and added the nether quartz ore.",
  },
  "1.4": {
    title: "the Pretty Scary Update",
    text: "The Pretty Scary Update added the wither, wither skeletons, command blocks, anvils, carrots, potatoes and item frames. It also added the boss fight and new decorative blocks.",
  },
  "1.3": {
    title: "the 1.3 update",
    text: "1.3 added emeralds, villager trading, desert and jungle temples, bookshelves and adventure mode. It also merged single-player and multiplayer into one codebase.",
  },
  "1.2": {
    title: "the 1.2 update",
    text: "1.2 added the jungle biome, ocelots, iron golems, new villager behaviour and more generated structures. It was the first release to use the new world format.",
  },
  "1.1": {
    title: "the 1.1 update",
    text: "1.1 added spawn eggs, beaches, superflat worlds and new language support. It was a smaller release focused on filling out the game's options.",
  },
  "1.0": {
    title: "the Adventure Update",
    text: "The Adventure Update added enchanting, brewing, villages, strongholds, the End and the ender dragon. It turned Minecraft into a game with a complete progression from spawn to credits.",
  },
};

const VERSIONS = {
  "26.4": {
    title: "Deep Freeze",
    text: "Deep Freeze opens up ice caves beneath cold biomes, with glowing ice crystals, falling icicles and brittle ice that cracks underfoot. It also adds the frostbite zombie, the freezing effect and ice balls, plus packed ice brick, snow brick and calcite building sets, jukebox playlists and the \"Flurry\" music disc.",
  },
  "26.3": {
    title: "Wilderness Bound",
    text: "Wilderness Bound adds the dappled forest with its poplar trees, shelf mushrooms and red shrubs. Explorers can find abandoned camps and new explorer maps, then rest on cushions or straw beds; the drop also adds wool and concrete stairs and slabs.",
  },
  "26.2": {
    title: "Chaos Cubed",
    text: "Chaos Cubed adds the sulfur caves biome, bubbling sulfur springs and the sulfur cube, a mob that absorbs blocks and takes on their physics. It also brings cinnabar and sulfur block sets, sulfur spikes, a friends list and experimental Vulkan rendering.",
  },
  "26.1.2": {
    title: "Tiny Takeover hotfix",
    text: "A hotfix for Tiny Takeover, released after 26.1.1 with bug fixes and stability improvements for the 26.1 line.",
  },
  "26.1.1": {
    title: "Tiny Takeover hotfix",
    text: "The first hotfix for Tiny Takeover. It fixes chat reporting when chat is enabled and keeps compatibility with 26.1 worlds and servers.",
  },
  "26.1": {
    title: "Tiny Takeover",
    text: "Tiny Takeover gives baby mobs new models and sounds, adds the golden dandelion that stops them ageing, and makes name tags craftable from paper and a metal nugget. It also adds a trumpet sound for note blocks placed on copper and moves the game to Java 25.",
  },
  "1.21.11": {
    title: "Mounts of Mayhem",
    text: "Mounts of Mayhem adds spears, the nautilus and zombie nautilus, the camel husk and parched mobs, and nautilus armour. It is the final game drop in the 1.21 line.",
  },
  "1.21.10": {
    title: "The Copper Age hotfix",
    text: "A hotfix for The Copper Age with bug fixes and stability improvements for the 1.21.9 release.",
  },
  "1.21.9": {
    title: "The Copper Age",
    text: "The Copper Age adds the copper golem, copper chests, copper tools and armour, shelves and a full copper building palette. Copper now ages through more stages, and lightning can be stored and redirected.",
  },
  "1.21.8": {
    title: "Chase the Skies hotfix",
    text: "A hotfix for Chase the Skies that fixes crashes and bugs found after 1.21.7.",
  },
  "1.21.7": {
    title: "Chase the Skies hotfix",
    text: "A hotfix for Chase the Skies with fixes for the happy ghast, locator bar and other issues reported after 1.21.6.",
  },
  "1.21.6": {
    title: "Chase the Skies",
    text: "Chase the Skies adds the happy ghast, dried ghast and ghastling, harnesses for flying and the player locator bar. It also updates clouds and brings a batch of quality-of-life changes.",
  },
  "1.21.5": {
    title: "Spring to Life",
    text: "Spring to Life fills the world with ambient life: fireflies, firefly bushes, wildflowers, leaf litter, falling leaves and new ambient sounds. It also adds cactus flowers, short and tall dry grass, and cold and warm variants of chickens, cows and pigs.",
  },
  "1.21.4": {
    title: "The Garden Awakens",
    text: "The Garden Awakens adds the pale garden biome, the creaking and creaking heart, pale oak wood, eyeblossoms and resin. The garden is quiet by day and dangerous at night.",
  },
  "1.21.3": {
    title: "Bundles of Bravery hotfix",
    text: "A hotfix for Bundles of Bravery that resolves crashes and other issues found after 1.21.2.",
  },
  "1.21.2": {
    title: "Bundles of Bravery",
    text: "Bundles of Bravery adds bundles to survival and brings a collection of combat and quality-of-life changes. It also updates ominous trial spawners and trial omen behaviour.",
  },
  "1.21.1": {
    title: "Tricky Trials hotfix",
    text: "A hotfix for Tricky Trials with bug fixes and stability improvements for the 1.21 release.",
  },
  "1.21": {
    title: "Tricky Trials",
    text: "Tricky Trials introduces trial chambers, the breeze and bogged mobs, the mace, wind charges, the crafter and ominous trial spawners. Trial keys and vaults turn combat into a repeatable loot hunt.",
  },
  "1.20.6": {
    title: "Armored Paws hotfix",
    text: "A hotfix for Armored Paws that fixes crashes and other issues found after 1.20.5.",
  },
  "1.20.5": {
    title: "Armored Paws",
    text: "Armored Paws adds armadillos, wolf armour and wolf variants. Armadillos roll up when threatened and shed scutes that can be crafted into armour for your wolf.",
  },
  "1.20.4": {
    title: "Bats and Pots hotfix",
    text: "A hotfix for Bats and Pots with bug fixes for the 1.20.3 release.",
  },
  "1.20.3": {
    title: "Bats and Pots",
    text: "Bats and Pots adds decorated pots, a new bat texture and model, and the /tick command. It also brings changes to trial spawner experiments and a large batch of bug fixes.",
  },
  "1.20.2": {
    title: "Trails & Tales update",
    text: "A bug-fix release for Trails & Tales that improves villager trading, networking and stability. It also adds the /random command and new loot table functions.",
  },
  "1.20.1": {
    title: "Trails & Tales hotfix",
    text: "A hotfix for Trails & Tales that fixes crashes and other issues found after 1.20.",
  },
  "1.20": {
    title: "Trails & Tales",
    text: "Trails & Tales adds archaeology, the cherry grove, bamboo wood, camels, sniffer, hanging signs and armour trims. It also adds chiseled bookshelves, calibrated sculk sensors, suspicious sand and suspicious gravel.",
  },
  "1.19.4": {
    title: "The Wild update",
    text: "A bug-fix release for The Wild with new accessibility options, the /ride and /damage commands, and changes to the creative inventory and display entities.",
  },
  "1.19.3": {
    title: "The Wild update",
    text: "A The Wild patch that adds the /fillbiome command and a new operator items tab. It also removes chat preview and changes vex and allay behaviour.",
  },
  "1.19.2": {
    title: "The Wild hotfix",
    text: "A hotfix for The Wild that fixes crashes and connection issues found after 1.19.1.",
  },
  "1.19.1": {
    title: "The Wild update",
    text: "A The Wild patch that adds chat reporting and message signing, and lets allays duplicate when given amethyst shards.",
  },
  "1.19": {
    title: "The Wild",
    text: "The Wild adds the deep dark, ancient city, warden, mangrove swamp, mud, frogs, tadpoles, allays, boats with chests and the recovery compass.",
  },
  "1.18.2": {
    title: "Caves & Cliffs Part II update",
    text: "A Caves & Cliffs Part II patch that adds the /place command and updates world generation for custom dimensions and datapacks.",
  },
  "1.18.1": {
    title: "Caves & Cliffs Part II hotfix",
    text: "A hotfix for Caves & Cliffs Part II with crash fixes and stability improvements.",
  },
  "1.18": {
    title: "Caves & Cliffs Part II",
    text: "Caves & Cliffs Part II rebuilds world generation with larger caves, aquifers, lush caves and dripstone caves. It raises the build height and changes ore distribution and mountain generation.",
  },
  "1.17.1": {
    title: "Caves & Cliffs Part I update",
    text: "A bug-fix release for Caves & Cliffs Part I with changes to axolotls, glow squid and powder snow.",
  },
  "1.17": {
    title: "Caves & Cliffs Part I",
    text: "Caves & Cliffs Part I adds copper, amethyst, deepslate, raw ores, axolotls, glow squid, goats, powder snow and candles. It also adds spyglasses, tinted glass and lightning rods.",
  },
  "1.16.5": {
    title: "Nether Update hotfix",
    text: "A hotfix for the Nether Update with stability and crash fixes.",
  },
  "1.16.4": {
    title: "Nether Update update",
    text: "A Nether Update patch that adds the social interactions screen and changes the /spreadplayers command.",
  },
  "1.16.3": {
    title: "Nether Update update",
    text: "A Nether Update patch with bug fixes and stability improvements.",
  },
  "1.16.2": {
    title: "Nether Update update",
    text: "A Nether Update patch that adds piglin brutes, changes bastion generation and improves performance.",
  },
  "1.16.1": {
    title: "Nether Update hotfix",
    text: "A hotfix for the Nether Update with crash and stability fixes.",
  },
  "1.16": {
    title: "the Nether Update",
    text: "The Nether Update transforms the Nether with netherite, ancient debris, piglins, hoglins, striders and new biomes. It also adds bastion remnants, ruined portals, soul speed and respawn anchors.",
  },
};

const GENERIC = {
  title: "Minecraft",
  text: "A Minecraft Java Edition release.",
};

const formatDate = (iso) => {
  if (!iso) return "";
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(String(iso));
  if (!m) return "";
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString(undefined, {
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
};

/**
 * Description and release date for a picker sub-version.
 * Exact game-drop text wins; otherwise use the family's update text, with a
 * short maintenance note for patch releases.
 */
export function getVersionInfo(version, releaseTime, familyId) {
  const v = String(version || "");
  const family = familyId || familyOfVersion(v);
  const exact = VERSIONS[v];
  const fam = FAMILIES[family] || GENERIC;
  let description = fam.text;

  if (exact) {
    description = exact.text;
  } else if (v !== family) {
    // Patch releases in older families do not have a unique write-up here.
    description = `Minecraft ${v} is a maintenance release for ${fam.title}. It focuses on bug fixes and stability while keeping the ${fam.title} feature set.`;
  }

  return {
    title: exact?.title || fam.title,
    released: formatDate(releaseTime),
    description,
  };
}

export { FAMILIES, VERSIONS };
