import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import { allowClipboard } from './review-helpers.js';

async function download(page, link) {
  const downloaded = page.waitForEvent('download');
  await link.click();
  const file = await downloaded;
  expect(await file.failure()).toBeNull();
  return readFile(await file.path());
}

test.beforeEach(({ page }) => {
  page.on('pageerror', (error) => {
    throw error;
  });
});

for (const [lang, width] of [
  ['ar', 390],
  ['en', 1280],
]) {
  test(
    'the three illustrated examples are usable without reserving a job in ' + lang,
    async ({ page, context, baseURL, browserName }) => {
      await context.addCookies([{ name: 'lang', value: lang, url: baseURL }]);
      await allowClipboard(context, browserName);
      await page.setViewportSize({ width, height: 850 });
      const jobs = [];
      page.on('request', (request) => {
        if (request.method() === 'POST' && request.url().endsWith('/jobs')) jobs.push(request.url());
      });
      const fits = async () => {
        await page.evaluate(() => document.fonts.ready);
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      };
      await page.goto('/');
      await fits();
      await expect(page.locator('.clock')).toContainText('0:28');
      const sample = page.locator('.sample-card');
      const bounds = () => sample.evaluate((card) => [card.offsetTop, card.offsetWidth, card.offsetHeight]);
      const initial = await bounds();
      await page.locator('#tapTape').click();
      await expect(page.locator('.player')).toHaveClass(/playing/);
      await page.locator('.play').click();
      await page.locator('.wave input').press('End');
      await expect(page.locator('#spoken')).toContainText('يقرأ أبي');
      expect(await bounds()).toEqual(initial);

      await page.locator('.showmore a').click();
      await expect(page).toHaveURL(/\/transcribe\/sample$/);
      await expect(page.locator('.cue')).toHaveCount(5);
      await page.locator('.cue-seek').nth(2).click();
      await expect(page.locator('.cue.playing')).toContainText('السنين');
      await page.locator('.play').click();
      await page.locator('[data-search-query]').fill('المصحف');
      await expect(page.locator('[data-search-count]')).toContainText('1');
      const time = page.locator('[data-cue-time]').first();
      expect((await time.boundingBox()).width).toBeGreaterThan((await time.boundingBox()).height);
      await fits();
      const transcript = (await page.locator('.cue-text').allTextContents()).join('\n');
      const links = page.locator('.result-actions a[download]');
      expect((await download(page, links.first())).toString().trimEnd()).toEqual(transcript);
      expect((await download(page, links.last())).toString()).toContain('00:00:13,498');
      await page.locator('[data-copy-all]').click();
      expect((await page.evaluate(() => navigator.clipboard.readText())).trimEnd()).toBe(transcript);

      await page.locator('nav a[href="/ocr"]').click();
      await fits();
      await page.locator('#excerpt').press('Home');
      await expect(page.locator('.spot.focused')).toHaveText('بعد');
      await page.locator('[data-act=nextLine]').click();
      await expect(page.locator('#readingCount')).toHaveText('2 / 5');
      await page.locator('.spot').last().click();
      await expect(page.locator('.spot').last()).toHaveClass(/focused/);
      await page.locator('.showmore a').click();
      await expect(page).toHaveURL(/\/ocr\/sample$/);
      await expect(page.locator('[data-ocr-page-text]')).toContainText('حلقة الفجر');
      const original = page.locator('.ocr-view-choice input[value=source]');
      if (width < 880) await original.check();
      await expect(page.locator('[data-ocr-source-viewport]')).toHaveAttribute('data-rendered-page', '1');
      const json = JSON.parse((await download(page, links.last())).toString());
      expect(json[0].content).toBe(await page.locator('[data-ocr-page-text]').textContent());
      await fits();

      await page.locator('nav a[href="/diacritize"]').click();
      await fits();
      await page.locator('#inkToggle').click();
      await expect(page.locator('#excerpt')).not.toHaveClass(/marks/);
      await page.locator('[data-act=rewrite]').click();
      await expect(page.locator('#excerpt')).toHaveClass(/marks/);
      await page.locator('[data-insert]').click();
      await expect(page.locator('#source-text')).toHaveValue(/بعد صلاة الفجر/);
      await page.locator('[data-clear]').click();
      await expect(page.locator('#source-text')).toHaveValue('');
      await page.locator('.showmore a').click();
      await expect(page).toHaveURL(/\/diacritize\/sample$/);
      const marked = page.locator('#marked');
      const first = await marked.textContent();
      await page.locator('[data-marked]').last().check();
      await expect(marked).not.toHaveText(first);
      const second = await marked.textContent();
      await page.locator('[data-marks]').uncheck();
      await expect(marked).not.toHaveClass(/marks/);
      await page.locator('[data-example-copy]').first().click();
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(second);
      expect((await download(page, links.first())).toString()).toBe(second);
      expect((await download(page, links.last())).subarray(0, 2).toString()).toBe('PK');
      await fits();
      expect(jobs).toEqual([]);
    },
  );
}

for (const [path, extension] of [
  ['/', 'mp3'],
  ['/ocr', 'pdf'],
  ['/diacritize', 'docx'],
]) {
  test('the example ' + extension + ' goes through the regular input and live job', async ({ page }) => {
    await page.goto(path);
    if (extension === 'docx') await page.locator('[name=input_mode][value=document]').check();
    const workspace = page.locator('[data-workspace]');
    await page.locator('.try-file').click();
    await expect(workspace.locator('.file-name')).toHaveText('fajr.' + extension);
    await expect(workspace.locator('.workspace-recovery')).not.toHaveAttribute('href', /jobs/);
    await workspace.locator('button[type=submit]:visible').click();
    const result = workspace.locator('.workspace-result .result');
    await expect(result).toBeVisible({ timeout: 60000 });
    await expect(page.locator('.sample-card')).toBeHidden();
    await expect(result).toHaveAttribute('data-job-id', /^[a-f0-9]{32}$/);
    if (extension === 'mp3') {
      await expect(result.locator('audio')).toHaveAttribute('src', /^blob:/);
      await result.locator('.play').click();
      await expect(result.locator('.player')).toHaveClass(/playing/);
      await page.goto(await workspace.locator('.workspace-recovery').getAttribute('href'));
      await expect(page.locator('.transcript-result')).toBeVisible();
      await expect(page.locator('.player')).toBeHidden();
    }
    if (extension === 'pdf')
      await expect(result.locator('[data-ocr-source-viewport]')).toHaveAttribute('data-rendered-page', '1');
    if (extension === 'docx') {
      await result.locator('.download-menu summary').click();
      expect((await download(page, result.locator('a[href$="/result"]'))).subarray(0, 2).toString()).toBe('PK');
    }
  });
}

for (const lang of ['ar', 'en']) {
  test(
    'phone input and example stay aligned across modes and engines in ' + lang,
    async ({ page, context, baseURL }) => {
      await context.addCookies([{ name: 'lang', value: lang, url: baseURL }]);
      const anchors = new Set();
      async function measure() {
        await page.evaluate(() => document.fonts.ready);
        const top = (selector) =>
          page.locator(selector).evaluate((node) => Math.round(node.getBoundingClientRect().top + scrollY));
        anchors.add([await top('[data-workspace]'), await top('.sample-card')].join('/'));
      }
      for (const width of [320, 390]) {
        await page.setViewportSize({ width, height: 850 });
        anchors.clear();
        await page.goto('/');
        await measure();
        await page.locator('.model-choice input[value=tinyasr]').check();
        await measure();
        await page.goto('/diacritize');
        await measure();
        await page.locator('[name=input_mode][value=document]').check();
        await measure();
        await page.goto('/ocr');
        await measure();
        await page.locator('.model-choice input').last().check();
        await measure();
        expect([...anchors]).toHaveLength(1);
      }
    },
  );
}
