// ASR and OCR keep their own routes and validation contracts. This controller owns
// only file selection, one submission attempt, and the accepted job's observation.
(() => {
  const app = window.arabiTools;
  const active = new Set(['reserving', 'uploading', 'validating', 'observing', 'reserved', 'queued', 'processing']);
  app.mount('[data-workspace="transcript"], [data-workspace="ocr"]', root => {
    const form = root.querySelector('#upload-form');
    const input = form.elements.file;
    const models = [...form.querySelectorAll('[name=model]')];
    const unavailable = new Set(models.filter(radio => radio.disabled));
    const hint = form.querySelector('.dropzone-hint');
    const privacy = root.querySelector(':scope > .privacy-note > span');
    const button = form.querySelector('[type=submit]');
    const progress = form.querySelector('.upload-progress');
    const bar = progress.querySelector('progress');
    const status = progress.querySelector('.submission-status');
    const percentLabel = progress.querySelector('.submission-percent');
    const detail = progress.querySelector('.server-detail');
    const error = form.querySelector('.error');
    const back = form.querySelector('.return-to-job');
    const lifetime = new AbortController();
    const attemptKey = `${form.dataset.tool}:attempt`;
    const modelKey = `${form.dataset.tool}:model`;
    let attempt = app.stored(attemptKey);
    // Only a page being left stores its attempt. A tab opened from this page
    // cannot inherit the identity of its still-active upload.
    app.store(attemptKey, null);
    const selectedModel = () => models.find(radio => radio.checked);
    const syncPrivacyVisibility = () => {
      const selectedPrivacy = selectedModel()?.dataset.privacy;
      const resultPrivacy = root.querySelector(':scope > .workspace-review .result .privacy-note > span')?.textContent;
      root.toggleAttribute('data-privacy-differs', Boolean(selectedPrivacy && resultPrivacy && selectedPrivacy !== resultPrivacy));
    };
    const syncModel = () => {
      const selected = selectedModel();
      if (!selected) return;
      if (hint && selected.dataset.limits) hint.textContent = selected.dataset.limits;
      if (selected.dataset.tooLarge) form.dataset.tooLarge = selected.dataset.tooLarge;
      if (privacy && selected.dataset.privacy) privacy.textContent = selected.dataset.privacy;
      syncPrivacyVisibility();
    };
    const storedModel = app.stored(modelKey);
    // A saved local-only choice needs an explicit switch before an external upload.
    const match = models.find(radio => radio.value === storedModel && (!radio.disabled || radio.value === form.dataset.preserveModel));
    if (match) match.checked = true;
    else if (storedModel && storedModel === form.dataset.preserveModel) {
      // A Wit-only build has no TinyASR radio to restore.
      for (const radio of models) radio.checked = false;
      form.querySelector('.model-choice').hidden = false;
    }
    syncModel();
    let state = { phase: 'idle', job: null };
    let generation = 0;
    let disposed = false;
    let uncertainUpload = false;
    let recovering = false;
    let recoveryTimer;
    const locked = () => active.has(state.phase);
    const current = run => !disposed && run === generation;
    const clearError = () => {
      error.hidden = true;
      back.hidden = true;
      input.setAttribute('aria-invalid', 'false');
    };
    const showError = (message, job, invalid = false) => {
      if (error.textContent !== message) error.textContent = message;
      error.hidden = false;
      back.hidden = !job;
      if (job) back.href = job;
      input.setAttribute('aria-invalid', String(invalid));
    };
    // A chosen file is one bar with the run button at its end. Result first: while the workspace
    // holds the result of the file still chosen, the bar folds into the result's card as its top
    // row and its button steps down to secondary. Choosing another file, or removing it, unfolds
    // it. The button stays the same element, so it keeps its focus. Folding above the visitor's
    // view would move the page, so then it waits until the input is back in view.
    let resultIsCurrent = false;
    const fold = () => {
      form.toggleAttribute('data-collapsed', resultIsCurrent);
      button.classList.toggle('primary', !resultIsCurrent);
      button.classList.toggle('secondary', resultIsCurrent);
    };
    const foldInView = () => {
      if (form.hasAttribute('data-collapsed') !== resultIsCurrent && form.getBoundingClientRect().top >= 0) fold();
    };
    window.addEventListener('scroll', foldInView, { passive: true, signal: lifetime.signal });
    const updateFile = app.fileSelection(form, button, locked, problem => {
      resultIsCurrent = false;
      fold();
      clearError();
      if (problem) showError(problem, null, true);
      // Without a file the run button is not shown; the drop zone takes its focus.
      if (!input.files.length && document.activeElement === button) input.focus({ preventScroll: true });
    }, lifetime.signal);
    const transition = (phase, message = '', percent) => {
      state = { ...state, phase };
      root.dataset.phase = phase;
      input.disabled = locked();
      for (const radio of models) radio.disabled = locked() || unavailable.has(radio);
      // Keep the user's Submit button focusable throughout the operation.
      button.setAttribute('aria-disabled', String(locked()));
      updateFile();
      progress.hidden = ['idle', 'invalid', 'failed'].includes(phase);
      if (status.textContent !== message) status.textContent = message;
      bar.hidden = !active.has(phase);
      bar.setAttribute('aria-label', message || form.dataset.observing);
      if (percent === undefined) bar.removeAttribute('value'); else bar.value = percent;
      percentLabel.textContent = percent === undefined ? '' : new Intl.NumberFormat(document.documentElement.lang, { style: 'percent' }).format(percent / 100);
      if (phase !== 'processing') detail.textContent = '';
    };
    for (const radio of models) {
      radio.addEventListener('change', () => {
        resultIsCurrent = false;
        fold();
        clearError();
        syncModel();
        app.store(modelKey, radio.value);
      }, { signal: lifetime.signal });
    }
    const observer = app.observeWorkspace(root, (phase, message, result, update) => {
      // The observer can confirm revocation before the recovery response arrives.
      if (phase === 'missing' && uncertainUpload) {
        releasedUpload();
        return;
      }
      if (phase === 'completed' && result) {
        resultIsCurrent = true; // The input stays locked while a job runs, so it is the file sent.
        foldInView();
      }
      syncPrivacyVisibility();
      if (app.isTerminal(phase)) {
        uncertainUpload = false;
        clearTimeout(recoveryTimer);
        attempt = null;
        app.store(attemptKey, null);
        clearError();
      }
      const serverBar = update.querySelector('progress[value]');
      transition(phase, message, serverBar ? serverBar.value : undefined);
      detail.textContent = update.querySelector('.page-progress')?.textContent || '';
      if (phase === 'failed') showError(message);
      if (phase === 'reserved' && uncertainUpload) void recoverUpload();
    });
    const { post } = app.submissions(form, lifetime.signal, () => state.phase === 'uploading', transition);
    function releasedUpload() {
      uncertainUpload = false;
      clearTimeout(recoveryTimer);
      // Recovery can finish while the visitor is on a link that folds away.
      // Keep unrelated focus in place; the selected file's button stays mounted.
      const focused = document.activeElement;
      if (progress.contains(focused) || focused === back || focused === root.querySelector('.retry-observation')) {
        button.focus({ preventScroll: true });
      }
      observer.begin();
      state.job = null;
      transition('failed');
      showError(form.dataset.failed);
    }
    async function recoverUpload() {
      if (recovering || !uncertainUpload || !state.job?.recover) return;
      clearTimeout(recoveryTimer);
      const run = generation;
      const job = state.job;
      recovering = true;
      try {
        const reply = await post(job.recover, new URLSearchParams(), { timeout: 15_000 });
        if (!current(run) || state.job !== job || !uncertainUpload || reply.retry !== true) return;
        // The server revoked the unused reservation under the same lock as
        // begin_upload. A late upload can no longer be accepted after we unlock.
        releasedUpload();
      } catch {
        // Keep retrying until either the observer or the HTTP response confirms release.
        if (current(run) && uncertainUpload && state.job === job) {
          recoveryTimer = setTimeout(() => { void recoverUpload(); }, 2_000);
        }
      } finally {
        if (current(run)) recovering = false;
      }
    }
    form.addEventListener('submit', async event => {
      event.preventDefault();
      if (locked()) return;
      const model = selectedModel();
      if (!model || unavailable.has(model)) {
        transition('invalid');
        showError(form.dataset.modelUnavailable || form.dataset.failed);
        return;
      }
      const problem = app.fileProblem(form);
      if (problem) { transition('invalid'); showError(problem, null, true); return; }
      const file = input.files[0];
      const run = ++generation;
      uncertainUpload = false;
      recovering = false;
      clearTimeout(recoveryTimer);
      observer.begin();
      state = { phase: 'idle', job: null };
      clearError();
      app.store(modelKey, model.value);
      transition('reserving', form.dataset.reserving);
      try {
        attempt ??= app.randomId();
        const reserveBody = new URLSearchParams({ attempt, model: model.value });
        const reservation = await post(form.dataset.reserve, reserveBody);
        if (!current(run)) return;
        state.job = reservation;
        observer.reserve(reservation);
        const body = new FormData();
        body.append('model', model.value);
        body.append('file', file);
        transition('uploading', form.dataset.uploading, 0);
        const reply = await post(reservation.upload, body, { upload: true });
        if (!current(run)) return;
        attempt = null;
        app.store(attemptKey, null);
        state.job = { ...reservation, ...reply };
        transition('observing', form.dataset.observing);
        // Set and announce the exact File before any result can be rendered.
        observer.watch(state.job, file);
      } catch (failure) {
        if (!current(run)) return;
        if (failure?.uncertain && state.job) {
          // An upload can have arrived even if its response was lost. Observe
          // its existing identity and keep duplicate submission locked.
          transition('observing', form.dataset.observing);
          uncertainUpload = true;
          observer.watch(state.job, file, { accepted: false });
          void recoverUpload();
        } else {
          observer.begin();
          state.job = null;
          transition('failed');
        }
        showError(failure?.error || form.dataset.failed, failure?.job || state.job?.next);
      }
    }, { signal: lifetime.signal });
    window.addEventListener('pagehide', () => { if (attempt) app.store(attemptKey, attempt); }, { signal: lifetime.signal });
    window.addEventListener('pageshow', event => { if (event.persisted) app.store(attemptKey, null); }, { signal: lifetime.signal });
    transition('idle');
    return () => {
      disposed = true;
      generation++;
      lifetime.abort();
      clearTimeout(recoveryTimer);
      observer.dispose();
    };
  });
})();
