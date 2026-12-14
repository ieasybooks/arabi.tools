// Browser controllers communicate with Topcoat only through documented DOM events.
(() => {
  const app = window.arabiTools ??= {};
  app.sources ??= new Map();
  app.stored = key => { try { return sessionStorage.getItem(key); } catch { return null; } };
  app.store = (key, value) => {
    try { if (value === null) sessionStorage.removeItem(key); else sessionStorage.setItem(key, value); } catch { /* Storage is optional. */ }
  };
  app.randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');
  // A late response in another tab can replace the shared last-job cookie.
  // Keep only an active job URL in this history entry, never its input.
  const rememberActive = path => {
    if ((history.state?.arabiJob ?? null) === path) return;
    try { history.replaceState({ ...history.state, arabiJob: path }, ''); }
    catch { /* The server's recovery link still works if history is unavailable. */ }
  };
  const activeJob = history.state?.arabiJob;
  const toolPath = location.pathname === '/' ? '/transcribe' : location.pathname.split('/jobs/')[0];
  if (activeJob?.startsWith(`${toolPath}/jobs/`) && activeJob !== location.pathname
      && performance.getEntriesByType('navigation')[0]?.type === 'reload') {
    location.replace(activeJob);
  }
  const mounts = [];
  const controllers = new Map();
  const discover = () => {
    for (const [root, dispose] of controllers) {
      if (!root.isConnected) { dispose?.(); controllers.delete(root); }
    }
    for (const [selector, initialize] of mounts) {
      for (const root of document.querySelectorAll(selector)) {
        if (!controllers.has(root)) controllers.set(root, initialize(root));
      }
    }
  };
  app.mount = (selector, initialize) => { mounts.push([selector, initialize]); discover(); };
  new MutationObserver(discover).observe(document.documentElement, { childList: true, subtree: true });
  // This also covers a local file reselected by a viewer on a direct job page.
  document.addEventListener('submit', event => {
    const form = event.target;
    if (!form.matches?.('.language-switch')) return;
    const localInput = document.querySelector('#source-text')?.value
      || [...document.querySelectorAll('input[type=file]')].some(input => input.files.length)
      || app.sources.size
      || document.querySelector('[data-result="ocr"][data-source-attached]:not([data-sample-page])');
    if (localInput && !window.confirm(form.dataset.reloadMessage)) event.preventDefault();
  });
  const extensionOf = name => {
    const dot = name.lastIndexOf('.');
    return dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
  };
  // Why the chosen file cannot be sent, in the form's own words, or null. A file of the wrong type
  // is named, isolated so its own direction cannot reorder the sentence. The server checks again.
  app.fileProblem = form => {
    const input = form.elements.file;
    const file = input.files[0];
    if (!file) return form.dataset.missing;
    if (input.files.length !== 1) return form.dataset.wrongType;
    if (!form.dataset.extensions.split(',').includes(extensionOf(file.name))) return form.dataset.wrongFile.replace('{name}', () => `\u2068${file.name}\u2069`);
    if (file.size > Number(form.dataset.maxBytes)) return form.dataset.tooLarge;
    return null;
  };
  // A file the tool cannot take is refused as it is chosen: it never becomes the file row, the
  // drop zone stays with the message, and the run button waits for a file it can send.
  app.fileSelection = (form, button, locked, changed, signal) => {
    const input = form.elements.file;
    const remove = form.querySelector('.remove-file');
    const update = () => {
      const file = input.files[0];
      const name = form.querySelector('.file-name');
      name.textContent = file?.name || '';
      // A long name is cut short on its one line; the whole of it shows on hover.
      name.title = file?.name || '';
      const size = form.querySelector('.file-size');
      if (size) {
        const divisor = !file || file.size < 1000 ? 1 : file.size < 1_000_000 ? 1000 : 1_000_000;
        const unit = divisor === 1 ? form.dataset.bytes : divisor === 1000 ? form.dataset.kilobytes : form.dataset.megabytes;
        size.textContent = file ? `${new Intl.NumberFormat(document.documentElement.lang, { maximumFractionDigits: 1 }).format(file.size / divisor)} ${unit} · ${file.name.split('.').pop().toUpperCase()}` : '';
      }
      const extension = file ? extensionOf(file.name) : '';
      for (const icon of form.querySelectorAll('.file-icon')) icon.hidden = !icon.dataset.extensions.split(',').includes(extension);
      if (remove) remove.disabled = locked() || !file;
      button.disabled = !file;
      form.querySelector('.dropzone').dataset.selected = String(Boolean(file));
    };
    // A sample becomes a normal file selection. Ignore late downloads if the user
    // has picked their own file, switched modes or submitted another request.
    const sample = form.querySelector('.try-file');
    let revision = 0;
    sample?.addEventListener('click', async () => {
      if (locked()) return;
      const current = ++revision;
      sample.disabled = true;
      try {
        const response = await fetch(sample.dataset.example, { signal });
        if (!response.ok) throw new Error();
        const blob = await response.blob();
        if (current !== revision || locked() || sample.closest('[hidden]')) return;
        const file = new File([blob], 'fajr.' + sample.dataset.example.split('.').pop(), { type: blob.type });
        const transfer = new DataTransfer();
        transfer.items.add(file);
        input.files = transfer.files;
        input.dispatchEvent(new Event('change', { bubbles: true }));
        button.focus({ preventScroll: true });
      } catch {
        if (!signal.aborted && current === revision && !locked()) changed(sample.dataset.failed);
      } finally {
        sample.disabled = false;
      }
    }, { signal });
    form.addEventListener('change', () => { revision++; }, { signal });
    input.addEventListener('change', () => {
      if (locked()) return;
      const problem = input.files.length ? app.fileProblem(form) : null;
      if (problem) input.value = '';
      update();
      changed(problem);
    }, { signal });
    remove?.addEventListener('click', () => {
      if (locked()) return;
      input.value = '';
      update();
      changed(null);
      // The file row is gone; the drop zone takes its place and the focus.
      input.focus({ preventScroll: true });
    }, { signal });
    update();
    return update;
  };
  // One in-flight submission or recovery request per workspace. A lost response
  // is ambiguous, whereas a validation error means the server refused the input.
  app.submissions = (form, signal, uploading, transition) => {
    let request;
    const abort = () => request?.abort();
    signal.addEventListener('abort', abort, { once: true });
    function post(url, body, { upload = false, timeout = 0 } = {}) {
      return new Promise((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        request = xhr;
        xhr.open('POST', url);
        xhr.responseType = 'json';
        xhr.timeout = timeout;
        if (upload) {
          const active = () => xhr === request && !signal.aborted && uploading();
          xhr.upload.onprogress = event => {
            if (active() && event.lengthComputable) {
              transition('uploading', form.dataset.uploading, Math.round(event.loaded / event.total * 100));
            }
          };
          xhr.upload.onload = () => { if (active()) transition('validating', form.dataset.validating); };
        }
        const finish = () => { if (request === xhr) request = null; };
        const uncertain = () => { finish(); reject({ error: form.dataset.failed, uncertain: true }); };
        xhr.onload = () => {
          finish();
          if (xhr.response?.error) reject({ ...xhr.response, status: xhr.status });
          else if (xhr.status === 413) reject({ error: form.dataset.tooLarge });
          else if (xhr.status >= 200 && xhr.status < 300 && xhr.response) resolve(xhr.response);
          else uncertain();
        };
        xhr.onerror = xhr.onabort = xhr.ontimeout = uncertain;
        xhr.send(body);
      });
    }
    return { post, abort };
  };
  const terminal = new Set(['completed', 'failed', 'cancelled', 'missing']);
  app.isTerminal = phase => terminal.has(phase);
  app.observeWorkspace = (root, changed) => {
    const bridge = root.querySelector('.workspace-bridge');
    const observer = root.querySelector('.workspace-observer');
    observer.hidden = true;
    const output = root.querySelector('.workspace-result');
    const delayed = root.querySelector('.observation-status');
    const retry = root.querySelector('.retry-observation');
    const back = root.querySelector('.workspace-recovery');
    const previous = root.querySelector('.previous-result');
    const view = root.querySelector('.view-result');
    const keepOpen = root.querySelector('.upload-progress .keep-open');
    const lifetime = new AbortController();
    let jobId = null;
    const language = document.querySelector('.language-switch input[name=back]');
    let resultPath = location.pathname;
    const clearRecovery = () => {
      if (back) back.hidden = true;
      if (language) language.value = resultPath;
    };
    let resultId = output.querySelector('[data-result]')?.dataset.jobId;
    let desired = '';
    let ended = false;
    let lastUpdate = Date.now();
    let retryTimer;
    const sync = () => {
      if (bridge.dataset.ack !== desired) {
        bridge.value = desired;
        bridge.dispatchEvent(new Event('input', { bubbles: true }));
      }
    };
    // When a result arrives, the progress line and the previous-result line above it fold away.
    // If they are all above the visitor's view, scroll by the space they took, so what the visitor
    // is reading does not move. A browser that anchors scrolling has then nothing left to correct.
    const holdReadingPosition = () => {
      const lines = [
        previous,
        root.querySelector('.upload-progress'),
        root.hasAttribute('data-privacy-differs') ? root.querySelector(':scope > .privacy-note') : null,
      ].filter(line => line?.getClientRects().length);
      const above = lines.every(line => line.getBoundingClientRect().bottom <= 0);
      const top = output.getBoundingClientRect().top;
      return () => {
        const moved = output.getBoundingClientRect().top - top;
        if (above && Math.abs(moved) >= 1) window.scrollBy(0, moved);
      };
    };
    const release = (id) => {
      if (id && app.sources.delete(id)) document.dispatchEvent(new CustomEvent('arabi:source', { detail: { jobId: id } }));
    };
    const read = () => {
      const update = observer.querySelector('[data-phase]');
      if (!update || ended || update.dataset.jobId !== jobId) return;
      lastUpdate = Date.now();
      if (delayed) delayed.hidden = true;
      if (retry) retry.hidden = true;
      const phase = update.dataset.phase;
      const result = update.querySelector('[data-result]');
      const hold = result && holdReadingPosition();
      if (keepOpen) keepOpen.hidden = !['queued', 'processing'].includes(phase);
      if (result) {
        if (resultId !== jobId) release(resultId);
        resultId = jobId;
        resultPath = back.pathname;
        output.replaceChildren(result);
        if (previous) previous.hidden = true;
        if (view) view.hidden = false;
      }
      if (phase === 'queued' || phase === 'processing') rememberActive(back.pathname);
      if (app.isTerminal(phase)) {
        if (phase === 'completed' && !result) return; // Keep the recovery path if rendering is incomplete.
        rememberActive(null);
        ended = true;
        desired = '';
        if (resultId !== jobId) release(jobId);
        sync(); // End the shard subscription without remounting the finished result.
      }
      changed(phase, update.querySelector('.status')?.textContent || '', result, update);
      // Let the form move focus off the recovery link before hiding it.
      if (phase === 'missing') clearRecovery();
      if (hold) hold();
    };
    const mutations = new MutationObserver(read);
    mutations.observe(observer, { childList: true, subtree: true, attributes: true, characterData: true });
    const timer = setInterval(() => {
      sync();
      if (jobId && !ended && Date.now() - lastUpdate > 45_000) {
        if (delayed) delayed.hidden = false;
        if (retry) retry.hidden = false;
      }
    }, 250);
    retry?.addEventListener('click', () => {
      const id = jobId;
      desired = '';
      sync();
      clearTimeout(retryTimer);
      retryTimer = setTimeout(() => {
        if (jobId !== id || ended) return;
        desired = id;
        lastUpdate = Date.now();
        sync();
      }, 0);
    }, { signal: lifetime.signal });
    view?.addEventListener('click', event => {
      event.preventDefault(); // Keep the page's URL; the result takes the focus instead.
      output.scrollIntoView({ block: 'nearest', behavior: 'instant' });
      output.focus({ preventScroll: true });
    }, { signal: lifetime.signal });
    const recover = reply => {
      if (back) { back.href = reply.next; back.hidden = false; }
      if (language) language.value = reply.next;
    };
    function markPrevious(isCurrent) {
      const result = output.querySelector('[data-result]');
      if (!previous || !result) return;
      previous.hidden = Boolean(isCurrent?.(result.dataset));
      if (!previous.hidden) {
        previous.textContent = result.dataset.model
          ? root.dataset.previousModel.replace('{model}', result.dataset.model)
          : root.dataset.previous;
      }
    }
    return {
      reserve: recover,
      markPrevious,
      begin() {
        rememberActive(null);
        if (keepOpen) keepOpen.hidden = true;
        if (jobId !== resultId) release(jobId);
        clearRecovery();
        jobId = null;
        desired = '';
        ended = false;
        if (delayed) delayed.hidden = true;
        if (retry) retry.hidden = true;
        sync();
        markPrevious();
      },
      watch(reply, file, { accepted = true } = {}) {
        if (accepted) rememberActive(reply.next);
        jobId = reply.job_id;
        ended = false;
        desired = jobId;
        lastUpdate = Date.now();
        if (file) {
          app.sources.set(jobId, file);
          document.dispatchEvent(new CustomEvent('arabi:source', { detail: { jobId } }));
        }
        recover(reply);
        sync();
        read();
      },
      dispose() {
        clearInterval(timer);
        clearTimeout(retryTimer);
        lifetime.abort();
        mutations.disconnect();
        desired = '';
        sync();
        release(jobId);
        release(resultId);
      },
    };
  };
})();
