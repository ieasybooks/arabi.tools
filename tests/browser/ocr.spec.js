import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

function pdf(pages) {
  const objects = ["<< /Type /Catalog /Pages 2 0 R >>", `<< /Type /Pages /Kids [${Array.from({ length: pages }, (_, i) => `${i + 3} 0 R`).join(" ")}] /Count ${pages} >>`];
  for (let i = 0; i < pages; i++) objects.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] /Resources << >> >>");
  let output = "%PDF-1.4\n";
  const offsets = [];
  objects.forEach((object, i) => { offsets.push(output.length); output += `${i + 1} 0 obj\n${object}\nendobj\n`; });
  const xref = output.length;
  output += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  offsets.forEach((offset) => { output += `${String(offset).padStart(10, "0")} 00000 n \n`; });
  output += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(output);
}

const text = "مرحبا بالعالم\nهذا نص من صفحة كتاب.";
for (const locale of [
  { code: "ar", dir: "rtl", name: "من الصورة إلى النص", waraqa: "ورقة", file: "ملف PDF أو صورة", submit: "ابدأ استخراج النص", done: "اكتمل استخراج النص.", downloads: ["تنزيل النص (TXT)", "تنزيل مستند Word (DOCX)", "تنزيل بيانات الصفحات (JSON)"], invalid: "الملف \u2068bad.gif\u2069 ليس بصيغة PDF أو JPG أو PNG.", unreadable: "لم نتمكن من قراءة الملف.", pageCap: "الملف يتجاوز الحد الأقصى البالغ 1000 صفحة.", waraqaCap: "الملف يتجاوز الحد الأقصى البالغ 25 صفحة.", waraqaHint: "25 صفحة", drivePrivacy: "نرسل الصفحات إلى Google Drive", waraqaPrivacy: "بنموذج ورقة", unavailable: "أداة استخراج النص غير متاحة مؤقتًا." },
  { code: "en", dir: "ltr", name: "Text from images", waraqa: "Waraqa", file: "PDF or image file", submit: "Extract text", done: "Text recognition complete.", downloads: ["Download text (.txt)", "Download Word document (.docx)", "Download pages (.json)"], invalid: "\u2068bad.gif\u2069 is not a PDF, JPG or PNG file.", unreadable: "We could not read this file.", pageCap: "The file exceeds the 1000-page limit.", waraqaCap: "The file exceeds the 25-page limit.", waraqaHint: "25 pages", drivePrivacy: "Pages are sent to Google Drive", waraqaPrivacy: "with Waraqa", unavailable: "Text recognition is temporarily unavailable." },
]) {
  async function open(page, url = "/ocr") {
    await page.goto(url);
    if (locale.code === "en") await page.getByRole("button", { name: "English", exact: true }).click();
    await expect(page.locator("html")).toHaveAttribute("lang", locale.code);
    await expect(page.locator("html")).toHaveAttribute("dir", locale.dir);
  }

  test(`OCR upload, live progress, preview and downloads in ${locale.code}`, async ({ page }) => {
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await open(page);
    await expect(page.getByRole("heading", { name: locale.name, exact: true })).toBeVisible();
    await expect(page.getByRole("radio", { name: "Google Drive", exact: true })).toBeChecked();
    await expect(page.locator(".privacy-note")).toContainText("Google Drive");
    if (process.env.OCR_SCREENSHOT_DIR) await page.screenshot({ path: join(process.env.OCR_SCREENSHOT_DIR, `ocr-upload-${locale.code}.png`), fullPage: true });
    await page.evaluate(() => { window.__sentinel = performance.timeOrigin; window.__fileInput = document.querySelector("[name=file]"); });
    await page.getByLabel(locale.file, { exact: true }).setInputFiles({ name: "book.pdf", mimeType: "application/pdf", buffer: pdf(3) });
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await expect(page.locator(".workspace-recovery")).toHaveAttribute("href", /\/ocr\/jobs\/[a-f0-9]{32}$/);
    await expect(page.getByRole("progressbar")).toBeVisible();
    await expect(page.locator(".submission-status")).toHaveText(locale.done, { timeout: 30_000 });
    expect(await page.evaluate(() => window.__sentinel === performance.timeOrigin && window.__fileInput === document.querySelector("[name=file]"))).toBe(true);
    await expect(page.locator("[data-ocr-position]")).toContainText("3");
    await expect(page.locator(".ocr-pages .ocr-page")).toHaveCount(1);
    await expect(page.locator("[data-ocr-page-text]").first()).toHaveText(text);
    if (process.env.OCR_SCREENSHOT_DIR) await page.screenshot({ path: join(process.env.OCR_SCREENSHOT_DIR, `ocr-result-${locale.code}.png`), fullPage: true });
    for (const [i, extension] of ["txt", "docx", "json"].entries()) {
      // Each download is listed in the Download menu, which closes after a choice.
      await page.locator(".download-menu summary").click();
      const link = page.getByRole("link", { name: locale.downloads[i], exact: true });
      const started = page.waitForEvent("download");
      await link.click();
      const download = await started;
      expect(download.suggestedFilename()).toBe(`book.${extension}`);
      expect(await download.failure()).toBeNull();
      const body = await readFile(await download.path());
      if (extension === "docx") expect(body.subarray(0, 2).toString()).toBe("PK");
      else if (extension === "json") expect(JSON.parse(body)).toEqual([1, 2, 3].map((page) => ({ page, content: text })));
      else expect(body.toString()).toBe([text, text, text].join("\n\nPAGE_SEPARATOR\n\n"));
    }
    if (process.env.OCR_SCREENSHOT_DIR) {
      await page.setViewportSize({ width: 390, height: 844 });
      await page.screenshot({ path: join(process.env.OCR_SCREENSHOT_DIR, `ocr-result-mobile-${locale.code}.png`), fullPage: true });
    }
    expect(errors).toEqual([]);
  });

  test(`OCR upload errors in ${locale.code}`, async ({ page }) => {
    await open(page);
    const file = page.getByLabel(locale.file, { exact: true });
    await file.setInputFiles({ name: "bad.gif", mimeType: "image/gif", buffer: Buffer.from("bad") });
    // An unsupported file is refused as it is chosen, by name: the drop zone stays, and without a
    // file there is no run button.
    await expect(page.getByRole("alert")).toHaveText(locale.invalid);
    await expect(page.locator(".file-row")).toBeHidden();
    await expect(page.locator("#upload-form [type=submit]")).toBeHidden();
    await expect(page.locator("#upload-form [type=submit]")).toBeDisabled();
    await file.setInputFiles({ name: "broken.pdf", mimeType: "application/pdf", buffer: Buffer.from("broken") });
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await expect(page.getByRole("alert")).toContainText(locale.unreadable);
    await file.setInputFiles({ name: "too-many.pdf", mimeType: "application/pdf", buffer: pdf(1001) });
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await expect(page.getByRole("alert")).toHaveText(locale.pageCap);
  });

  test(`OCR Waraqa model picker, 25-page cap, and local run in ${locale.code}`, async ({ page }) => {
    test.skip(!process.env.WARAQA_MODEL_CACHE && !process.env.CI, "WARAQA_MODEL_CACHE is not set");
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await open(page);
    const waraqa = page.getByRole("radio", { name: locale.waraqa, exact: true });
    await expect(waraqa).toBeEnabled();
    await waraqa.check();
    await expect(page.locator(".dropzone-hint")).toContainText(locale.waraqaHint);
    await expect(page.locator("[data-workspace='ocr'] > .privacy-note")).toContainText(locale.waraqaPrivacy);

    // Selected model persists in sessionStorage across reloads with matching limits and privacy text.
    await page.reload();
    await expect(page.getByRole("radio", { name: locale.waraqa, exact: true })).toBeChecked();
    await expect(page.locator(".dropzone-hint")).toContainText(locale.waraqaHint);
    await expect(page.locator("[data-workspace='ocr'] > .privacy-note")).toContainText(locale.waraqaPrivacy);

    const file = page.getByLabel(locale.file, { exact: true });
    await file.setInputFiles({ name: "too-many-waraqa.pdf", mimeType: "application/pdf", buffer: pdf(26) });
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await expect(page.getByRole("alert")).toHaveText(locale.waraqaCap);

    const arabicPng = await readFile(new URL("../fixtures/arabic_ocr.png", import.meta.url));
    await file.setInputFiles({ name: "arabic_ocr.png", mimeType: "image/png", buffer: arabicPng });

    // Hold the first Waraqa upload after reservation so we can verify its recovery page shows
    // Waraqa's local disclosure immediately and never temporarily discloses Google Drive.
    let markHeld;
    let releaseUpload;
    const uploadHeld = new Promise((resolve) => { markHeld = resolve; });
    const heldUpload = new Promise((resolve) => { releaseUpload = resolve; });
    await page.route("**/ocr/jobs/*/document", async (route) => {
      markHeld();
      await heldUpload;
      await route.continue();
    }, { times: 1 });
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await uploadHeld;
    const recoveryLink = page.locator(".workspace-recovery");
    await expect(recoveryLink).toBeVisible();
    await expect(recoveryLink).toHaveAttribute("href", /\/ocr\/jobs\/[a-f0-9]{32}$/);
    const recoveryHref = await recoveryLink.getAttribute("href");
    const recoveryPage = await page.context().newPage();
    try {
      await recoveryPage.goto(recoveryHref);
      const recoveryPrivacy = recoveryPage.locator(".job > .privacy-note");
      await expect(recoveryPrivacy).toBeVisible();
      await expect(recoveryPrivacy).toContainText(locale.waraqaPrivacy);
      await expect(recoveryPrivacy).not.toContainText("Google Drive");
    } finally {
      await recoveryPage.close();
      releaseUpload();
    }

    await expect(page.locator(".submission-status")).toHaveText(locale.done, { timeout: 60_000 });
    await expect(page.locator("#upload-form")).toHaveAttribute("data-collapsed", "");
    const inputPrivacy = page.locator("[data-workspace='ocr'] > .privacy-note");
    const resultPrivacy = page.locator("[data-result='ocr'] .privacy-note");
    await expect(page.locator("[data-result='ocr']")).toHaveAttribute("data-model", locale.waraqa);
    await expect(inputPrivacy).toBeHidden();
    await expect(resultPrivacy).toBeVisible();
    await expect(resultPrivacy).toContainText(locale.waraqaPrivacy);
    const recognized = await page.locator("[data-ocr-page-text]").first().innerText();
    expect(recognized.replace(/[\u064b-\u065f\u0670]/g, "")).toContain("اللغة العربية");
    expect(/[\u064b-\u065f\u0670]/.test(recognized)).toBe(true);

    // Switching models after completion unfolds the bar, surfaces the selected engine's privacy
    // disclosure while preserving the prior result's provenance, and labels the prior result while re-running.
    const drive = page.getByRole("radio", { name: "Google Drive", exact: true });
    await drive.check();
    await expect(page.locator("#upload-form")).not.toHaveAttribute("data-collapsed");
    await expect(page.locator("#upload-form [type=submit]")).toHaveClass(/\bprimary\b/);
    await expect(inputPrivacy).toBeVisible();
    await expect(inputPrivacy).toContainText(locale.drivePrivacy);
    await expect(resultPrivacy).toBeVisible();
    await expect(resultPrivacy).toContainText(locale.waraqaPrivacy);

    // Switching back to the displayed result's engine collapses back to one privacy line.
    await waraqa.check();
    await expect(inputPrivacy).toBeHidden();
    await expect(resultPrivacy).toBeVisible();
    await expect(resultPrivacy).toContainText(locale.waraqaPrivacy);

    // Switch to Google Drive again and submit.
    await drive.check();
    await expect(inputPrivacy).toBeVisible();
    await expect(inputPrivacy).toContainText(locale.drivePrivacy);
    await page.getByRole("button", { name: locale.submit, exact: true }).click();
    await expect(page.locator(".previous-result")).toContainText(locale.waraqa);
    await expect(page.locator(".submission-status")).toHaveText(locale.done, { timeout: 30_000 });
    await expect(page.locator("[data-result='ocr']")).toHaveAttribute("data-model", "Google Drive");
    await expect(inputPrivacy).toBeHidden();
    await expect(resultPrivacy).toBeVisible();
    await expect(resultPrivacy).toContainText(locale.drivePrivacy);

    // Switching from a Google Drive result back to Waraqa shows Waraqa's local disclosure while
    // keeping Google Drive provenance on the displayed result.
    await waraqa.check();
    await expect(inputPrivacy).toBeVisible();
    await expect(inputPrivacy).toContainText(locale.waraqaPrivacy);
    await expect(resultPrivacy).toBeVisible();
    await expect(resultPrivacy).toContainText(locale.drivePrivacy);
    expect(errors).toEqual([]);
  });

  test(`OCR unavailable in ${locale.code}, transcription still available`, async ({ page }) => {
    await open(page, "http://127.0.0.1:3205/ocr");
    await expect(page.locator(".workspace-entry").getByRole("status")).toContainText(locale.unavailable);
    await expect(page.locator("#upload-form")).toHaveCount(0);
    await page.goto("http://127.0.0.1:3205/transcribe");
    await expect(page.locator("#upload-form")).toBeVisible();
  });
}
