// The lens follows the typeset words, even after the Arabic font loads.
(() => {
  const $ = (id) => document.getElementById(id);
  if (!$('reader') && !$('inkDesk')) return;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const lines = Array.from(document.querySelectorAll('#reader [data-line]'), (line) => line.textContent);
  let readingLine = 0,
    readingWord = 2,
    inkShown = true;
  const turns = [2, 1, 7, 3, 3],
    linesY = [96, 118, 140, 162, 184],
    bookAngle = -5;
  let followFrame,
    nibFrame,
    stage,
    wordMaps = [],
    sceneObserver;
  function fitTools() {
    cancelAnimationFrame(followFrame);
    cancelAnimationFrame(nibFrame);
    sceneObserver?.disconnect();
    if ($('reader')) {
      const scene = $('reader');
      const align = () => {
        // The finished reader hides the example. Hidden SVG text has no character positions.
        if (!scene.getClientRects().length || !scene.querySelector('[data-line]').getNumberOfChars()) return;
        wordMaps = lines.map((cue, i) => {
          const line = scene.querySelector('text[data-line="' + i + '"]');
          let start = 0;
          return cue.split(' ').map((text) => {
            const end = start + text.length;
            const right = line.getStartPositionOfChar(start).x,
              left = line.getEndPositionOfChar(end - 1).x;
            start = end + 1;
            return {
              x: (right + left) / 2,
              y: linesY[i] - 5,
              width: Math.max(8, Math.abs(right - left)),
              text,
            };
          });
        });
        stage = null;
        openAt(readingLine, readingWord, false);
      };
      align();
      document.fonts.ready.then(align);
      sceneObserver = new ResizeObserver(() => {
        if (!scene.isConnected) sceneObserver.disconnect();
        else align();
      });
      sceneObserver.observe(scene);
      let down = null,
        moved = false;
      function inspect(ev, drag = false) {
        const pt = new DOMPoint(ev.clientX, ev.clientY).matrixTransform($('leaf').getScreenCTM().inverse());
        if (!wordMaps.length) return;
        const row = linesY.findIndex((y) => Math.abs(y - 5 - pt.y) <= 11);
        if (row < 0) return;
        const near = wordMaps[row].findIndex((w) => Math.abs(w.x - pt.x) <= w.width / 2 + 2.6);
        if (near < 0 || (row === readingLine && near === readingWord)) return;
        openAt(row, near, !drag);
      }
      scene.addEventListener('pointerdown', (e) => {
        if (!e.isPrimary || e.button !== 0) return;
        down = { x: e.clientX, y: e.clientY, id: e.pointerId };
        moved = false;
        scene.setPointerCapture(e.pointerId);
      });
      scene.addEventListener('pointermove', (e) => {
        if (down?.id !== e.pointerId) return;
        if (!moved && Math.hypot(e.clientX - down.x, e.clientY - down.y) < 7) return;
        moved = true;
        inspect(e, true);
      });
      scene.addEventListener('pointerup', (e) => {
        if (down?.id === e.pointerId) inspect(e, moved);
        down = null;
      });
      scene.addEventListener('pointercancel', () => (down = null));
    }
    if ($('inkDesk')) {
      setWriting(inkShown, false);
      $('inkDesk').addEventListener('click', () => setWriting(true, true));
      document
        .querySelectorAll('[name=model]')
        .forEach((r) => r.addEventListener('change', () => setWriting(inkShown, false)));
    }
  }
  function moveLine(delta) {
    const row = (readingLine + delta + linesY.length) % linesY.length;
    openAt(row, turns[row]);
  }
  function openAt(line, word, animate = true) {
    if (!$('reader') || !wordMaps.length) return;
    readingLine = line;
    readingWord = word;
    const target = wordMaps[line]?.[word];
    if (!target) return;
    const { x, y, width } = target;
    const highlight = $('pageWord');
    highlight.setAttribute('x', x - width / 2 - 1.5);
    highlight.setAttribute('y', y - 10.7);
    highlight.setAttribute('width', width + 3);
    highlight.setAttribute('height', 21);
    const excerpt = $('excerpt');
    if (excerpt.dataset.line !== String(line)) {
      excerpt.dataset.line = String(line);
      excerpt.replaceChildren();
      wordMaps[line].forEach(({ text }, i) => {
        const token = document.createElement('span');
        token.className = 'spot';
        token.dataset.act = 'word';
        token.dataset.i = i;
        token.textContent = text;
        if (i) excerpt.append(' ');
        excerpt.append(token);
      });
    }
    excerpt.querySelector('.focused')?.classList.remove('focused');
    excerpt.children[word].classList.add('focused');
    const count = line + 1 + ' / ' + linesY.length;
    $('readingCount').textContent = count;
    $('lensStatus').textContent = count + ' · ' + target.text;
    const place = (u, v) => {
      const r = (bookAngle * Math.PI) / 180;
      const cx = 260 + (u - 260) * Math.cos(r) - (v - 126) * Math.sin(r),
        cy = 126 + (u - 260) * Math.sin(r) + (v - 126) * Math.cos(r);
      const angle = 139 + Math.max(0, v - 91) * 0.48;
      $('grip').setAttribute('transform', 'rotate(' + angle + ')');
      const scale = Math.min(2.04, 92 / width);
      $('through').parentNode.setAttribute('transform', 'rotate(' + bookAngle + ') scale(' + scale + ')');
      $('through').setAttribute('x', -u);
      $('through').setAttribute('y', -v);
      $('lens').setAttribute('transform', 'translate(' + cx + ' ' + cy + ')');
      stage = [u, v];
    };
    cancelAnimationFrame(followFrame);
    if (reduced.matches || !stage || !animate) return place(x, y);
    const [a, b] = stage,
      start = performance.now();
    const move = (now) => {
      if (!$('lens')) return;
      const pct = Math.max(0, Math.min(1, (now - start) / 290)),
        k = 1 - Math.pow(1 - pct, 3);
      place(a + (x - a) * k, b + (y - b) * k);
      if (pct < 1) followFrame = requestAnimationFrame(move);
    };
    followFrame = requestAnimationFrame(move);
  }
  function setWriting(visible, animate) {
    cancelAnimationFrame(nibFrame);
    inkShown = visible;
    const nib = $('nib');
    if (!nib) return;
    const marks = [...$('inkDesk').querySelectorAll('.vowel')];
    const rest = [361, 154];
    const change = () => {
      const data = $('excerpt').dataset;
      const selected = document.querySelector('input[name=model]:checked')?.value;
      const content = visible ? (selected === 'catt' ? data.catt : data.shakkelha) : data.original;
      $('excerpt').textContent = content.split('. ').slice(0, 2).join('. ') + '.';
      $('excerpt').classList.toggle('marks', visible);
      $('inkToggle').querySelector('span').textContent = visible
        ? $('inkToggle').dataset.hide
        : $('inkToggle').dataset.show;
      $('inkToggle').setAttribute('aria-controls', 'excerpt');
    };
    const pen = (x, y, tilt = -32) =>
      nib.setAttribute('transform', 'translate(' + x + ' ' + y + ') rotate(' + tilt + ')');
    const reveal = (n) => marks.forEach((mark, i) => mark.setAttribute('opacity', i < n ? '1' : '0'));
    change();
    if (!animate || reduced.matches || !visible) {
      pen(...rest);
      reveal(visible ? marks.length : 0);
      return;
    }
    const points = [rest, ...marks.map((m) => m.dataset.point.split(',').map(Number)), rest];
    const start = performance.now(),
      durations = [240, 135, 125, 125, 172, 114, 152, 165, 370];
    reveal(0);
    const write = (now) => {
      if (!nib.isConnected) return;
      let phase = 0,
        ms = now - start;
      while (phase < durations.length && ms >= durations[phase]) ms -= durations[phase++];
      if (phase >= durations.length) {
        pen(...rest);
        reveal(marks.length);
        return;
      }
      const [a, b] = points[phase],
        [x, y] = points[phase + 1];
      const q = Math.max(0, ms / durations[phase]),
        k = q * q * (3 - 2 * q),
        lift = Math.sin(q * Math.PI);
      pen(a + (x - a) * k, b + (y - b) * k - lift * (phase === 8 ? 22 : 8), -32 + lift * 4);
      reveal(phase);
      nibFrame = requestAnimationFrame(write);
    };
    nibFrame = requestAnimationFrame(write);
  }
  function turnPageKey(e) {
    if (!e.target.closest('#excerpt') || !wordMaps.length) return;
    const len = wordMaps[readingLine].length;
    if (e.key === 'ArrowLeft')
      readingWord + 1 < len
        ? openAt(readingLine, readingWord + 1)
        : openAt((readingLine + 1) % wordMaps.length, 0);
    else if (e.key === 'ArrowRight') {
      const r = (readingLine + wordMaps.length - 1) % wordMaps.length;
      readingWord ? openAt(readingLine, readingWord - 1) : openAt(r, wordMaps[r].length - 1);
    } else if (e.key === 'ArrowDown') moveLine(1);
    else if (e.key === 'ArrowUp') moveLine(-1);
    else if (e.key === 'Home') openAt(readingLine, 0);
    else if (e.key === 'End') openAt(readingLine, len - 1);
    else return;
    e.preventDefault();
  }
  document.addEventListener('keydown', turnPageKey);
  document.addEventListener('click', (e) => {
    const el = e.target.closest('[data-act]');
    if (!el) return;
    switch (el.dataset.act) {
      case 'word':
        openAt(readingLine, +el.dataset.i);
        break;
      case 'nextLine':
        moveLine(1);
        break;
      case 'prevLine':
        moveLine(-1);
        break;
      case 'ink':
        setWriting(!inkShown, !inkShown);
        break;
      case 'rewrite':
        setWriting(true, true);
        break;
    }
  });
  reduced.addEventListener('change', () => {
    if (!reduced.matches) return;
    if ($('reader')) openAt(readingLine, readingWord, false);
    if ($('inkDesk')) setWriting(inkShown, false);
  });
  fitTools();
})();
