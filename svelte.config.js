import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

export default {
  // Consistent preprocessing for the Svelte 5 + Vite build.
  preprocess: vitePreprocess(),
};
