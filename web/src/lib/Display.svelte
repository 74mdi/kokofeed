<script lang="ts">
  // The display controls: theme, accent and corner shape. Each change applies at once and is
  // saved by the parent, so there is no separate save step to forget.
  import type { Appearance } from "./appearance";
  import { accentNote } from "./appearance";
  import { ACCENTS, parseHex, SHAPES, THEMES } from "./palette";
  import { themeFileName, themeName } from "./theme-file";
  import * as core from "./core";
  import { plainProblem } from "./problem";

  let {
    appearance,
    onchange,
  }: { appearance: Appearance; onchange: (next: Appearance) => void } = $props();

  let typed = $state("");
  let invalid = $state(false);
  let fileError = $state("");

  $effect(() => {
    typed = appearance.accent;
    invalid = false;
  });

  const FONTS = [
    { kind: "paper_mono", name: "Mono" },
    { kind: "system", name: "System" },
    { kind: "system_mono", name: "Code" },
  ];
  const SIZES = [
    { scale: 0.9, name: "Small" },
    { scale: 1, name: "Normal" },
    { scale: 1.15, name: "Large" },
  ];
  const LINES = [
    { height: 1.3, name: "Tight" },
    { height: 1.5, name: "Normal" },
    { height: 1.8, name: "Loose" },
  ];
  const DENSITIES = [
    { value: "comfortable", name: "Comfortable" },
    { value: "compact", name: "Compact" },
  ];

  const note = $derived(accentNote(appearance));
  const custom = $derived(appearance.accent !== "" && !ACCENTS.some((a) => a.hex === appearance.accent));

  function set(next: Partial<Appearance>) {
    onchange({ ...appearance, ...next });
  }

  const customName = $derived.by(() => {
    if (!appearance.custom) return "";
    try {
      return themeName(JSON.parse(appearance.custom));
    } catch {
      return "Imported theme";
    }
  });

  function exportTheme() {
    try {
      const json = appearance.custom || core.themeFileJson(appearance);
      const url = URL.createObjectURL(new Blob([json], { type: "application/json" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = themeFileName(JSON.parse(json));
      link.click();
      URL.revokeObjectURL(url);
      fileError = "";
    } catch (e) {
      fileError = plainProblem(e);
    }
  }

  async function importTheme(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    try {
      const checked = core.readThemeFile(await file.text());
      fileError = "";
      set({ custom: checked });
    } catch (e) {
      fileError = plainProblem(e);
    }
    input.value = "";
  }

  function commitTyped() {
    if (typed.trim() === "") {
      invalid = false;
      set({ accent: "" });
      return;
    }
    const hex = parseHex(typed);
    if (!hex) {
      invalid = true;
      return;
    }
    invalid = false;
    set({ accent: hex });
  }
</script>

<section class="display" id="display-panel" aria-label="Display">
  <div class="field">
    <span class="name" id="display-theme">Theme</span>
    <div class="seg" role="group" aria-labelledby="display-theme">
      {#each THEMES as name (name)}
        <button
          type="button"
          class:on={appearance.theme === name}
          aria-pressed={appearance.theme === name}
          onclick={() => set({ theme: name })}
        >{name}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-accent">Accent</span>
    <div class="accents" role="group" aria-labelledby="display-accent">
      <button
        type="button"
        class="own"
        class:on={appearance.accent === ""}
        aria-pressed={appearance.accent === ""}
        onclick={() => set({ accent: "" })}
      >Theme</button>
      {#each ACCENTS as accent (accent.name)}
        <button
          type="button"
          class="swatch"
          style:--swatch={accent.hex}
          class:on={appearance.accent === accent.hex}
          aria-pressed={appearance.accent === accent.hex}
          aria-label={accent.name}
          title={accent.name}
          onclick={() => set({ accent: accent.hex })}
        ></button>
      {/each}
      <div class="custom" class:on={custom}>
        <label class="pick" title="Pick any colour">
          <span class="dot" style:--swatch={appearance.accent || "#6b6b69"}></span>
          <input
            type="color"
            value={appearance.accent || ACCENTS[0].hex}
            aria-label="Custom accent colour"
            oninput={(e) => set({ accent: e.currentTarget.value })}
          />
        </label>
        <input
          class="hex"
          class:bad={invalid}
          aria-label="Accent as a hex value"
          aria-invalid={invalid}
          placeholder="hex"
          spellcheck="false"
          autocomplete="off"
          bind:value={typed}
          onchange={commitTyped}
          onblur={commitTyped}
        />
      </div>
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-corners">Corners</span>
    <div class="seg" role="group" aria-labelledby="display-corners">
      {#each SHAPES as shape (shape)}
        <button
          type="button"
          class:on={appearance.shape === shape}
          aria-pressed={appearance.shape === shape}
          onclick={() => set({ shape })}
        >{shape}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-type">Type</span>
    <div class="seg" role="group" aria-labelledby="display-type">
      {#each FONTS as font (font.kind)}
        <button
          type="button"
          class:on={appearance.font === font.kind}
          aria-pressed={appearance.font === font.kind}
          onclick={() => set({ font: font.kind })}
        >{font.name}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-size">Text</span>
    <div class="seg" role="group" aria-labelledby="display-size">
      {#each SIZES as size (size.scale)}
        <button
          type="button"
          class:on={appearance.scale === size.scale}
          aria-pressed={appearance.scale === size.scale}
          onclick={() => set({ scale: size.scale })}
        >{size.name}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-lines">Lines</span>
    <div class="seg" role="group" aria-labelledby="display-lines">
      {#each LINES as line (line.height)}
        <button
          type="button"
          class:on={appearance.lineHeight === line.height}
          aria-pressed={appearance.lineHeight === line.height}
          onclick={() => set({ lineHeight: line.height })}
        >{line.name}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-spacing">Spacing</span>
    <div class="seg" role="group" aria-labelledby="display-spacing">
      {#each DENSITIES as density (density.value)}
        <button
          type="button"
          class:on={appearance.density === density.value}
          aria-pressed={appearance.density === density.value}
          onclick={() => set({ density: density.value })}
        >{density.name}</button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="name" id="display-file">File</span>
    <div class="files" role="group" aria-labelledby="display-file">
      <button type="button" class="file" onclick={exportTheme}>Export</button>
      <label class="file">
        Import
        <input type="file" accept=".json,application/json" onchange={importTheme} />
      </label>
      {#if appearance.custom}
        <button type="button" class="file" onclick={() => set({ custom: "" })}>
          Remove {customName}
        </button>
      {/if}
    </div>
  </div>

  {#if fileError}
    <p class="note bad" role="alert">{fileError}</p>
  {:else if invalid}
    <p class="note bad" role="alert">A hex colour looks like #8fb4e8 or #abc.</p>
  {:else if note}
    <p class="note" role="status">{note}</p>
  {/if}
</section>

<style>
  .display {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--line);
    background: var(--surface);
    font-size: var(--text-sm);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .name {
    color: var(--ink2);
    min-width: 4rem;
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .seg button {
    min-height: 32px;
    padding: 0 var(--space-3);
    text-transform: capitalize;
    border-right: 1px solid var(--line);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    background: var(--accent);
    color: var(--on-accent);
  }
  .accents {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .own {
    min-height: 32px;
    padding: 0 var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    color: var(--ink2);
  }
  .own.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .swatch {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    background: var(--swatch);
    border: 1px solid var(--line);
  }
  .swatch.on {
    outline: 2px solid var(--ink);
    outline-offset: 1px;
  }
  .custom {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-height: 32px;
    padding: 0 var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
  }
  .custom.on {
    border-color: var(--accent);
  }
  .pick {
    position: relative;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    cursor: pointer;
  }
  .pick input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    background: none;
    opacity: 0;
    min-height: 0;
    cursor: pointer;
  }
  .dot {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--swatch);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .hex {
    width: 5.5rem;
    min-height: 0;
    padding: 0;
    border: 0;
    background: none;
    font-family: var(--font);
    text-transform: lowercase;
  }
  .hex.bad {
    color: var(--danger);
  }
  .files {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .file {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 32px;
    padding: 0 var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    color: var(--ink2);
    cursor: pointer;
    font-size: var(--text-sm);
  }
  .file:hover {
    color: var(--ink);
  }
  .file input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    min-height: 0;
    padding: 0;
    border: 0;
    cursor: pointer;
  }
  .note {
    margin: 0;
    color: var(--ink2);
  }
  .note.bad {
    color: var(--danger);
  }
</style>
