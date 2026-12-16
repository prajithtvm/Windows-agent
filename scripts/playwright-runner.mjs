// Optional Playwright browser automation bridge for SKYDESK.
// Usage: node scripts/playwright-runner.mjs --url "https://www.google.com" --query "latest React documentation"

import { argv, exit, stdout, stderr } from "node:process";

function getArg(flag) {
  const idx = argv.indexOf(flag);
  return idx >= 0 && idx + 1 < argv.length ? argv[idx + 1] : null;
}

const url = getArg("--url") || "https://react.dev";
const query = getArg("--query");

async function main() {
  let playwright;
  try {
    playwright = await import("playwright");
  } catch {
    stderr.write("Playwright package is not installed. Run `npm i -D playwright` to enable structured browser automation.\n");
    exit(2);
  }

  const browser = await playwright.chromium.launch({
    headless: false,
    channel: "chrome",
  }).catch(() => playwright.chromium.launch({ headless: false }));

  try {
    const page = await browser.newPage();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 20000 });

    if (query) {
      const searchInput = page.locator('input[type="search"], input[name="q"], input[placeholder*="Search" i]').first();
      if (await searchInput.count()) {
        await searchInput.fill(query);
        await searchInput.press("Enter");
        await page.waitForLoadState("domcontentloaded", { timeout: 15000 }).catch(() => {});
      }
    }

    const title = await page.title();
    const currentUrl = page.url();
    const textExcerpt = await page.evaluate(() => {
      const text = document.body?.innerText || "";
      return text.replace(/\s+/g, " ").trim().slice(0, 4500);
    });

    stdout.write(JSON.stringify({ title, url: currentUrl, textExcerpt }));
  } finally {
    await browser.close().catch(() => {});
  }
}

main().catch((err) => {
  stderr.write(String(err));
  exit(1);
});

