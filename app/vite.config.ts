import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({ plugins: [svelte()], clearScreen: false, build: { target: "safari16", modulePreload: false } });
