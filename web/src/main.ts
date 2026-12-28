import { mount } from "svelte";
import "./theme.css";
import "./app.css";
import App from "./App.svelte";

mount(App, { target: document.getElementById("app") as HTMLElement });

// The worker keeps the built app on the device so it opens with no network. A browser that
// refuses service workers still runs the app, so a failure here changes nothing on screen.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/app/sw.js", { scope: "/app/" }).catch(() => {});
  });
}
