// SPDX-License-Identifier: GPL-3.0-only
// Soak test of the web player: for a long time, random keys and pages in a real browser against real servers.
//
//   INFRASONIC_SOAK_SECS=600 scripts/e2e-servers.sh node crates/web/tests/soak.mjs <player URL> [chromium|firefox|webkit]
//
// Servers and the player's URL as for browser.mjs; INFRASONIC_SOAK_SEED replays a run. Checks: no errors in the
// page, playback moves on whenever it plays, and (in Chromium, which measures it) the JavaScript heap stays flat.
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const playwright = require("playwright");

const [url, engine = "chromium"] = process.argv.slice(2);
const servers = (process.env.INFRASONIC_E2E_SERVERS || "")
  .split(";")
  .filter(Boolean)
  .map((s) => s.split("="));
const secs = Number(process.env.INFRASONIC_SOAK_SECS || 0);
let seed = BigInt(process.env.INFRASONIC_SOAK_SEED || Date.now()) | 1n;
if (!url || servers.length === 0 || !secs) {
  console.error("usage: INFRASONIC_SOAK_SECS=... INFRASONIC_E2E_SERVERS=... node soak.mjs <url> [browser]");
  process.exit(2);
}

/** xorshift64*, as the Rust soak tests have it, so that a seed replays a run. */
function next() {
  const mask = (1n << 64n) - 1n;
  seed ^= seed >> 12n;
  seed = (seed ^ (seed << 25n)) & mask;
  seed ^= seed >> 27n;
  return Number(((seed * 0x2545f4914f6cdd1dn) & mask) >> 11n);
}
const below = (n) => next() % n;

const launch = {
  chromium: { args: ["--autoplay-policy=no-user-gesture-required", "--enable-precise-memory-info"] },
  firefox: { firefoxUserPrefs: { "media.autoplay.default": 0, "media.autoplay.block-webaudio": false } },
  webkit: {},
}[engine];
const browser = await playwright[engine].launch(launch);

// What a user does, with how often: keys of the player, its pages, an album played.
const KEYS = [" ", " ", "Shift+ArrowRight", "Shift+ArrowRight", "Shift+ArrowLeft", "ArrowRight", "ArrowLeft", "=", "-", "r", "q", "y"];
const PAGES = ["#/albums/random", "#/albums/alphabeticalByName", "#/albums/newest", "#/artists", "#/songs", "#/genres", "#/playlists", "#/settings/playback", "#/queue"];

async function playAlbum(page) {
  await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
  const cards = page.locator(".grid .card a.name");
  await cards.first().waitFor({ timeout: 20000 });
  await cards.nth(below(await cards.count())).click();
  await page.click(".actions-row button.primary", { timeout: 20000 });
}

/** Seconds shown in the player bar, the song and whether it plays. */
function state(page) {
  return page.evaluate(() => {
    const t = document.querySelector("#position")?.textContent || "0:00";
    return {
      position: t.split(":").reduce((a, x) => a * 60 + Number(x), 0),
      title: document.querySelector(".player .title")?.textContent || "",
      playing: document.querySelector("#play svg")?.dataset.icon === "Pause",
      heap: performance.memory?.usedJSHeapSize,
    };
  });
}

let failed = 0;
for (const [name, server] of servers) {
  const errors = [];
  // A browser of its own for each server: the login is kept in the page's storage.
  const context = await browser.newContext({ viewport: { width: 1280, height: 860 } });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(`console: ${m.text()}`);
  });
  page.on("dialog", (d) => d.dismiss());
  await page.goto(url + "#/login");
  await page.waitForSelector(".login form");
  await page.fill("#url", server);
  await page.fill("#user", "admin");
  await page.fill("#password", "admin");
  await page.click("#login");
  await page.waitForSelector(".grid .card", { timeout: 20000 });
  await playAlbum(page);

  const start = Date.now();
  const deadline = start + secs * 1000;
  const warmup = Math.min(Math.max(secs * 100, 5000), 120000);
  let baseline;
  let steps = 0;
  let songs = 0;
  let last = { title: "", position: -1 };
  let progressAt = Date.now();
  try {
    while (Date.now() < deadline) {
      await page.waitForTimeout(100 + below(600));
      const s = await state(page);
      if (s.title !== last.title && s.title) songs++;
      if (!s.playing || s.title !== last.title || s.position !== last.position) progressAt = Date.now();
      last = s;
      if (Date.now() - progressAt > 15000) throw new Error(`playing but stuck at ${s.title} ${s.position} s`);
      if (baseline === undefined && Date.now() - start > warmup) baseline = s.heap;
      const r = below(100);
      if (r < 55) {
        await page.evaluate(() => document.activeElement?.blur());
        await page.keyboard.press(KEYS[below(KEYS.length)]);
      } else if (r < 85) {
        await page.evaluate((h) => { location.hash = h; }, PAGES[below(PAGES.length)]);
      } else {
        await playAlbum(page);
      }
      steps++;
    }
    const end = await state(page);
    const relevant = errors.filter((e) => !/favicon|ERR_ABORTED/.test(e));
    if (relevant.length) throw new Error(`errors in the page:\n  ${relevant.slice(0, 20).join("\n  ")}`);
    if (songs <= 10) throw new Error(`too little playback: ${songs} songs`);
    if (baseline && end.heap && end.heap > baseline + 64 * 1024 * 1024) {
      throw new Error(`JavaScript heap ${baseline} -> ${end.heap} bytes`);
    }
    console.log(`  ok   ${engine} against ${name}: ${secs} s, ${steps} steps, ${songs} songs, heap ${baseline} -> ${end.heap}`);
  } catch (e) {
    failed++;
    console.log(`  FAIL ${engine} against ${name}: ${String(e.message || e).split("\n").slice(0, 22).join("\n")}`);
  }
  await context.close();
}
await browser.close();
process.exit(failed ? 1 : 0);
