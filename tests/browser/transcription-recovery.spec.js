import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import { allowClipboard, baseURL, openTranscript, speech } from "./review-helpers.js";

const scenario = "http://127.0.0.1:9804/test/unfinished";
test.afterEach(async ({ request }) => {
  expect((await request.delete(scenario)).ok()).toBe(true);
});

for (const [locale, warning, marker, damaged] of [
  ["ar", "التفريغ جزئي", "[لم يُفرّغ ", "أعد تصديره من المصدر"],
  ["en", "Partial transcript", "[Untranscribed ", "Export it again from the original source"],
]) {
  test(`partial transcript, clipboard and downloads agree in ${locale}`, async ({ page, context, browserName }) => {
    await allowClipboard(context, browserName);
    await context.addCookies([{ name: "lang", value: locale, url: baseURL }]);
    await page.goto("/transcribe");
    const mock = await page.request.post(scenario);
    expect(mock.ok()).toBe(true);
    await page.locator("[name=file]").setInputFiles(speech);
    await page.locator("form:has([name=file]) [type=submit]").first().click();
    const result = page.locator('[data-result="transcript"]');
    await expect(result.locator(".partial-warning")).toBeVisible({ timeout: 60_000 });
    await expect(result.locator(".partial-warning")).toContainText(warning);
    await expect(result).not.toContainText("do not publish");
    const gap = result.locator(".cue-text").filter({ hasText: marker });
    await expect(gap).toHaveCount(1);
    const gapText = await gap.textContent();
    await page.setViewportSize({ width: 320, height: 760 });
    await expect(result.locator(".partial-warning")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
    await result.locator(".download-menu summary").click();
    for (const label of locale === "ar"
      ? ["تنزيل النص الجزئي (TXT)", "تنزيل الترجمة الجزئية (SRT)"]
      : ["Download partial text (.txt)", "Download partial subtitles (.srt)"]) {
      await expect(result.getByRole("link", { name: label, exact: true })).toBeVisible();
    }
    await result.locator(".download-menu summary").click();
    const path = `/transcribe/jobs/${await result.getAttribute("data-job-id")}`;
    const txt = await page.request.get(`${path}/transcript.txt`);
    const srt = await page.request.get(`${path}/transcript.srt`);
    expect(txt.headers()["content-disposition"]).toContain("speech-partial.txt");
    expect(srt.headers()["content-disposition"]).toContain("speech-partial.srt");
    expect(await srt.text()).toContain(gapText);
    expect(await txt.text()).toContain(gapText);
    await result.locator("[data-copy-all]").click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(await txt.text());
    await openTranscript(page, path, locale);
    await expect(page.locator(".job .status")).toContainText(warning);
    await expect(gap).toHaveText(gapText);
    await openTranscript(page, path, locale === "ar" ? "en" : "ar");
    await expect(result.locator(".cue-text").filter({ hasText: locale === "ar" ? "[Untranscribed " : "[لم يُفرّغ " })).toHaveCount(1);
  });

  test(`damaged MP3 explains how to retry in ${locale}`, async ({ page, context }) => {
    await context.addCookies([{ name: "lang", value: locale, url: baseURL }]);
    await page.goto("/transcribe");
    const buffer = await readFile(speech);
    // Break a middle frame while leaving probe metadata intact.
    expect(buffer.readUInt16BE(16424)).toBe(0xfff3);
    buffer.fill(0, 16424, 16426);
    await page.locator("[name=file]").setInputFiles({ name: "damaged.mp3", mimeType: "audio/mpeg", buffer });
    await page.locator("form:has([name=file]) [type=submit]").first().click();
    const problem = page.locator("form:has([name=file]) .error");
    await expect(problem).toBeVisible();
    await expect(problem).toContainText(damaged);
    await expect(page.locator('[data-result="transcript"]')).toHaveCount(0);
  });
}
