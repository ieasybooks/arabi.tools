import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { allowClipboard } from "./review-helpers.js";

const sample = fileURLToPath(new URL("../../src/app/samples/fajr.mp3", import.meta.url));
for (const [lang, width, duration, local, unavailable] of [
  ["ar", 320, "10 دقائق", "على خادمنا باستخدام TinyASR", "النموذج المختار غير متاح"],
  ["en", 1280, "10 minutes", "on our server with TinyASR", "The selected model is temporarily unavailable"],
]) {
  test(`TinyASR keeps the local choice, transcript and downloads in ${lang}`, async ({ page, context, browserName, baseURL }) => {
    test.skip(!process.env.TINYASR_MODEL_CACHE && !process.env.CI, "TINYASR_MODEL_CACHE is not set");
    await context.addCookies([{ name: "lang", value: lang, url: baseURL }]);
    await allowClipboard(context, browserName);
    await page.setViewportSize({ width, height: 850 });
    await page.goto("/");
    const wit = page.getByRole("radio", { name: "Wit.ai", exact: true });
    const tiny = page.getByRole("radio", { name: "TinyASR", exact: true });
    const privacy = page.locator("[data-workspace] > .privacy-note");
    const hint = page.locator(".dropzone-hint");
    await expect(wit).toBeChecked();
    await expect(wit).toHaveAccessibleDescription(lang === "ar" ? "3 ساعات" : "3 hours");
    await expect(tiny).toHaveAccessibleDescription(duration);
    await expect(privacy).toContainText("Wit.ai");
    await expect(hint).toContainText(lang === "ar" ? "3 ساعات" : "3 hours");
    await tiny.check();
    await expect(privacy).toContainText(local);
    await expect(hint).toContainText(duration);
    await page.reload();
    await expect(tiny).toBeChecked();
    await expect(privacy).toContainText(local);
    await expect(hint).toContainText(duration);
    await page.evaluate(() => document.fonts.ready);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);

    await page.locator("#audio").setInputFiles(sample);
    let release;
    const hold = new Promise(resolve => { release = resolve; });
    await page.route("**/transcribe/jobs/*/audio", async route => {
      await hold;
      await route.continue();
    }, { times: 1 });
    await page.locator("#upload-form [type=submit]").click();
    const recovery = await context.newPage();
    try {
      const link = page.locator(".workspace-recovery");
      await expect(link).toBeVisible();
      await expect(wit).toBeDisabled();
      await expect(tiny).toBeDisabled();
      await recovery.goto(await link.getAttribute("href"));
      await expect(recovery.locator(".job > .privacy-note")).toContainText(local);
      await expect(recovery.locator(".job > .privacy-note")).not.toContainText("Wit.ai");
    } finally {
      release();
      await recovery.close();
    }
    const result = page.locator('[data-result="transcript"]');
    await expect(result).toHaveAttribute("data-model", "TinyASR", { timeout: 60_000 });
    await expect(result.locator(".cues")).toContainText("صلاة الفجر");
    await expect(result.locator(".privacy-note")).toContainText(local);
    await expect(privacy).toBeHidden();
    const job = `/transcribe/jobs/${await result.getAttribute("data-job-id")}`;
    const text = await (await page.request.get(`${job}/transcript.txt`)).text();
    await result.locator("[data-copy-all]").click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(text);
    await wit.check();
    await expect(privacy).toBeVisible();
    await expect(privacy).toContainText("Wit.ai");
    await expect(result.locator(".privacy-note")).toContainText(local);
    await expect(result.locator(".privacy-note")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    await page.locator("#upload-form [type=submit]").click();
    await expect(page.locator(".previous-result")).toContainText("TinyASR");
    await expect(result).toHaveAttribute("data-model", "Wit.ai", { timeout: 30_000 });
    await page.goto(job);
    await expect(result.locator(".privacy-note")).toContainText(local);
    await expect(result.locator(".cue-time").first()).toBeVisible();
  });

  test(`a saved TinyASR choice cannot silently switch to Wit when unavailable in ${lang}`, async ({ page, context }) => {
    const url = "http://127.0.0.1:3205/transcribe";
    await context.addCookies([{ name: "lang", value: lang, url }]);
    await page.addInitScript(() => sessionStorage.setItem("transcribe:model", "tinyasr"));
    await page.goto(url);
    const tiny = page.getByRole("radio", { name: "TinyASR", exact: true });
    await expect(tiny).toBeDisabled();
    await expect(tiny).toBeChecked();
    await page.locator("#audio").setInputFiles(sample);
    const requests = [];
    page.on("request", r => { if (r.url().endsWith("/jobs")) requests.push(r.url()); });
    await page.locator("#upload-form [type=submit]").click();
    await expect(page.getByRole("alert")).toContainText(unavailable);
    expect(requests).toEqual([]);
    await page.getByRole("radio", { name: "Wit.ai", exact: true }).check();
    await expect(page.locator("[data-workspace] > .privacy-note")).toContainText("Wit.ai");
    await page.locator("#upload-form [type=submit]").click();
    await expect(page.locator("#upload-form")).toHaveAttribute("data-collapsed", "", { timeout: 30_000 });
    const file = await page.locator(".file-name").boundingBox();
    const submit = await page.locator("#upload-form [type=submit]").boundingBox();
    expect(submit.y).toBeLessThan(file.y + file.height);
    expect(submit.y + submit.height).toBeGreaterThan(file.y);
  });
}
