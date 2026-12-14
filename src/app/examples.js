// The page keeps its native form and job controls. Samples use the same reader and player.
(() => {
  const app = (window.arabiTools ??= {});
  const help = document.getElementById('help');
  document.getElementById('guide').addEventListener('click', () => {
    document.querySelectorAll('.player audio').forEach((audio) => audio.pause());
    help.showModal();
    help.scrollTop = 0;
  });
  help.addEventListener('click', (event) => {
    if (event.target !== help) return;
    const box = help.getBoundingClientRect();
    if (
      event.clientX < box.left ||
      event.clientX > box.right ||
      event.clientY < box.top ||
      event.clientY > box.bottom
    )
      help.close();
  });
  document.addEventListener('change', (event) => {
    const field = event.target;
    if (field.matches('[data-marks]')) {
      field
        .closest('.comparison,.diacritize-result')
        .querySelector('#marked,#diacritized-text')
        .classList.toggle('marks', field.checked);
    }
  });
  const comparison = document.getElementById('sample-vowels');
  if (comparison) {
    const marked = comparison.querySelector('#marked');
    const status = comparison.querySelector('[data-copy-status]');
    const fallback = comparison.querySelector('[data-copy-fallback]');
    const syncModel = () => {
      const model = comparison.querySelector('[data-marked]:checked');
      marked.textContent = model.dataset.marked;
      comparison
        .querySelectorAll('[data-format]')
        .forEach((link) => (link.href = model.dataset[link.dataset.format]));
      status.textContent = '';
      fallback.replaceChildren();
    };
    comparison.querySelectorAll('[data-marked]').forEach((r) => r.addEventListener('change', syncModel));
    comparison
      .querySelectorAll('[data-example-copy]')
      .forEach((b) =>
        b.addEventListener('click', () => app.copyText(marked.textContent, { status, fallback })),
      );
    syncModel();
  }
  const clock = (time) =>
    [Math.floor(time / 3600), Math.floor(time / 60) % 60, Math.floor(time) % 60]
      .slice(time >= 3600 ? 0 : 1)
      .map((v, i) => (i ? String(v).padStart(2, '0') : v))
      .join(':');
  const seconds = (srt) =>
    srt
      .replace(',', '.')
      .split(':')
      .reduce((total, part) => total * 60 + Number(part), 0);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  function rotate(wheel, time, duration) {
    const $ = (id) => document.getElementById(id);
    const p = Math.min(1, time / duration),
      from = Math.sqrt(4 - 3 * p),
      to = Math.sqrt(1 + 3 * p);
    const take = 256 + 28 * (2 - to);
    // Turn the hubs in proportion to the changing radius of the tape.
    const a = -73 * duration * (2 - from),
      b = -73 * duration * (to - 1);
    wheel.setAttribute('transform', 'rotate(' + b + ')');
    $('feedHub').setAttribute('transform', 'rotate(' + (a - b) + ')');
    const x = 226 - 28 * (2 - from);
    $('leftPack').setAttribute('d', 'M190 122H' + x + 'Q' + (x + 8) + ' 148 ' + x + ' 174H190Z');
    $('rightPack').setAttribute('d', 'M292 122H' + take + 'Q' + (take - 8) + ' 148 ' + take + ' 174H292Z');
  }

  app.player = (root, file) => {
    if (!root || (!file && !root.dataset.timings)) return;
    const events = new AbortController();
    const listen = (element, name, fn) => element?.addEventListener(name, fn, { signal: events.signal });
    const audio = root.querySelector('audio'),
      button = root.querySelector('.play'),
      range = root.querySelector('input');
    const tape = root.closest('.sample-card')?.querySelector('#tapTape');
    const wheel = tape?.querySelector('#wheel');
    const spoken = root.closest('.sample-card')?.querySelector('#spoken');
    const lines = spoken?.dataset.lines.trim().split('\n');
    const cues = [...root.closest('.result,.sample-card').querySelectorAll('[data-cue]')];
    const starts = cues.length
      ? cues.map((el) => seconds(el.dataset.start))
      : root.dataset.timings
          .trim()
          .split('\n\n')
          .map((block) => seconds(block.split('\n')[1].split(' ')[0]));
    const wave = root.querySelector('.wave'),
      clockLabel = root.querySelector('.clock');
    const failure = () => {
      root.querySelector('.play-error').textContent = root.dataset.error;
    };
    // A cached whole-file response may have no seekable range. Give the small
    // recording the same seekable blob URL as a browser-held upload.
    let url;
    const attach = (blob) => {
      if (events.signal.aborted) return;
      url = URL.createObjectURL(blob);
      audio.src = url;
    };
    if (file) attach(file);
    else {
      fetch(audio.dataset.sample, { signal: events.signal })
        .then((response) => {
          if (!response.ok) throw new Error();
          return response.blob();
        })
        .then(attach)
        .catch(() => {
          if (!events.signal.aborted) failure();
        });
    }
    root.hidden = false;
    let frame,
      previous = -1;
    function ready(enabled) {
      button.disabled = range.disabled = !enabled;
      if (tape) tape.disabled = !enabled;
      for (const cue of cues) {
        const seek = cue.querySelector('.cue-seek');
        if (seek) seek.disabled = !enabled;
      }
    }
    ready(false);
    listen(audio, 'loadedmetadata', () => ready(true));
    function tick() {
      cancelAnimationFrame(frame);
      const duration = audio.duration;
      if (!(duration > 0 && Number.isFinite(duration))) return;
      const time = audio.currentTime;
      range.max = duration;
      range.value = time;
      range.setAttribute('aria-valuetext', clock(time));
      const label = clock(time) + ' / ' + clock(duration);
      if (clockLabel.textContent !== label) clockLabel.textContent = label;
      wave.style.setProperty('--position', (time / duration) * 100 + '%');
      // Binary search keeps seeking independent of transcript length.
      let lo = 0,
        hi = starts.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        if (starts[mid] <= time) lo = mid + 1;
        else hi = mid;
      }
      const active = Math.max(0, lo - 1);
      if (previous !== active) {
        cues[previous]?.classList.remove('playing');
        cues[active]?.classList.add('playing');
        if (spoken) spoken.textContent = lines[active];
        previous = active;
      }
      if (wheel && !reduced.matches) {
        rotate(wheel, time, duration);
        if (!audio.paused) frame = requestAnimationFrame(tick);
      }
    }
    function sync() {
      root.classList.toggle('playing', !audio.paused);
      const label = audio.paused ? root.dataset.play : root.dataset.pause;
      button.setAttribute('aria-label', label);
      tape?.setAttribute('aria-label', label);
      tick();
    }
    function play() {
      document.querySelectorAll('.player audio').forEach((other) => {
        if (audio !== other) other.pause();
      });
      audio.play().catch((e) => {
        if (e.name !== 'AbortError' && !events.signal.aborted) failure();
      });
    }
    function toggle() {
      if (audio.paused) play();
      else audio.pause();
    }
    listen(button, 'click', toggle);
    listen(tape, 'click', toggle);
    listen(range, 'input', () => {
      audio.currentTime = Number(range.value);
      tick();
    });
    for (const event of ['loadedmetadata', 'durationchange', 'timeupdate', 'seeked', 'play', 'pause', 'ended'])
      listen(audio, event, sync);
    listen(reduced, 'change', tick);
    listen(audio, 'error', failure);
    cues.forEach((cue, i) => {
      const seek = cue.querySelector('.cue-seek');
      if (!seek) return;
      seek.hidden = false;
      listen(seek, 'click', () => {
        audio.currentTime = starts[i];
        play();
      });
    });
    sync();
    return () => {
      events.abort();
      cancelAnimationFrame(frame);
      audio.pause();
      if (url) {
        audio.removeAttribute('src');
        audio.load();
        URL.revokeObjectURL(url);
      }
    };
  };
  const sample = document.querySelector('.sample-card .player');
  if (sample) {
    app.player(sample);
    document.querySelector('.upload')?.addEventListener('submit', () => sample.querySelector('audio').pause());
  }
})();
