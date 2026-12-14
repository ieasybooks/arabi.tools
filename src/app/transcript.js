// Enhances both initial and live-added transcript roots. Cue text is captured
// once before highlighting; copy and search never read decorated text back.
(() => {
  const app = (window.arabiTools ??= {});
  if (app.transcripts) return;

  function enhance(root) {
    const events = new AbortController();
    const unbind = app.player(root.querySelector(".player"), app.sources.get(root.dataset.jobId));
    const cues = [...root.querySelectorAll("[data-cue]")];
    const elements = cues.map((cue) => cue.querySelector(".cue-text"));
    const texts = elements.map((element) => element.textContent);
    const copyOverride = root.hasAttribute("data-copy-text") ? JSON.parse(root.dataset.copyText) : null;
    const region = root.querySelector(".cues");
    const select = root.querySelector("[data-cue-select]");
    const status = root.querySelector("[data-copy-status]");
    const fallback = root.querySelector("[data-copy-fallback]");
    const on = (element, type, listener) => element?.addEventListener(type, listener, { signal: events.signal });
    const show = (segment) => {
      const cue = cues[segment];
      const area = region.getBoundingClientRect();
      const box = cue.getBoundingClientRect();
      if (box.top < area.top || box.bottom > area.bottom) {
        region.scrollTop += box.top - area.top - 12;
      }
      select.selectedIndex = segment;
      return elements[segment];
    };
    const search = app.search.attach(root.querySelector("[data-search]"), {
      texts,
      show,
      element: (segment) => elements[segment],
      label: (segment) => select.options[segment].textContent,
    });
    root.querySelector("[data-transcript-controls]").hidden = false;
    const copy = (text) => app.copyText(text, { status, fallback });
    on(root.querySelector("[data-copy-all]"), "click", () => {
      void copy(copyOverride ?? texts.map((text) => `${text}\n`).join(""));
    });
    on(select, "change", () => {
      show(select.selectedIndex);
      // Phones: the page scrolls the transcript, so the chosen cue comes to the top of the screen,
      // under the toolbar while a search keeps it there.
      if (/auto|scroll/.test(getComputedStyle(region).overflowY)) return;
      const bar = root.querySelector(".result-toolbar");
      const top = bar && getComputedStyle(bar).position === "sticky" ? Math.max(0, bar.getBoundingClientRect().bottom) : 0;
      window.scrollBy(0, cues[select.selectedIndex].getBoundingClientRect().top - top - 12);
    });
    on(root.querySelector("[data-show-timestamps]"), "change", (event) => {
      root.classList.toggle("timestamps-hidden", !event.target.checked);
    });
    for (const [segment, cue] of cues.entries()) {
      const button = cue.querySelector("[data-copy-cue]");
      button.hidden = false;
      on(button, "click", () => void copy(texts[segment]));
    }
    root.dataset.transcriptReady = "true";
    return () => {
      unbind?.();
      events.abort();
      search.dispose();
      fallback.replaceChildren();
      delete root.dataset.transcriptReady;
    };
  }

  app.transcripts = true;
  app.mount('[data-result="transcript"]', enhance);
})();
