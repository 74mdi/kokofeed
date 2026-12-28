import { mount } from "svelte";
import "./theme.css";
import "./app.css";
import Gallery from "./Gallery.svelte";
import { applyAppearance, parseAppearance } from "./lib/appearance";

const params = new URLSearchParams(location.search);
applyAppearance(
  parseAppearance(
    JSON.stringify({
      theme: params.get("theme") ?? "dark",
      accent: params.get("accent") ?? "",
      shape: params.get("shape") ?? "sharp",
    }),
  ),
);
mount(Gallery, { target: document.getElementById("app") as HTMLElement });
