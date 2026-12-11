<script>
  // Renders an icon from icons.js by name, e.g. <Icon name="Play" />.
  import { ICONS } from "../icons.js";

  let { name, size = "" } = $props();

  const svg = $derived(ICONS[name] || "");
</script>

{@html svg}
