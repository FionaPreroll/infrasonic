// SPDX-License-Identifier: GPL-3.0-only
// The web player against the hostile Subsonic server (crates/e2e, module hostile; red-team
// campaigns R1 and R6).
//
//   cargo run -p infrasonic-e2e --bin hostile-server -- 127.0.0.1:4040 &
//   node crates/web/tests/hostile.mjs <player URL> http://127.0.0.1:4040 [chromium|firefox|webkit]
//
// It logs in to the server's `payloads` scenario, whose every text field carries a payload of
// testdata/hostile/payloads.json and whose URLs point elsewhere or to javascript:, file: and the
// like, walks through every page and plays a song. It fails on any script of the server that
// runs (window.__hostile), any violation of the Content Security Policy, any link the player
// makes from a server URL that is not http(s), and any request that takes the credentials to
// another host.
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const playwright = require("playwright");

const [url, hostile, engine = "chromium"] = process.argv.slice(2);
if (!url || !hostile) {
  console.error("usage: node hostile.mjs <player URL> <hostile server URL> [browser]");
  process.exit(2);
}
const server = `${hostile.replace(/\/$/, "")}/payloads`;

const browser = await playwright[engine].launch(
  engine === "chromium" ? { args: ["--autoplay-policy=no-user-gesture-required"] } : {},
);
const context = await browser.newContext({ viewport: { width: 1280, height: 860 } });
const page = await context.newPage();

const problems = [];
let failed = 0;

async function step(name, fn) {
  try {
    await fn();
    console.log(`  ok   ${name}`);
  } catch (e) {
    failed++;
    console.log(`  FAIL ${name}: ${String(e.message || e).split("\n")[0]}`);
  }
}

// Violations of the policy, recorded before the page's own scripts run.
await context.addInitScript(() => {
  window.__csp = [];
  document.addEventListener("securitypolicyviolation", (e) =>
    window.__csp.push(`${e.violatedDirective} ${e.blockedURI}`),
  );
});
page.on("pageerror", (e) => problems.push(`pageerror: ${e.message}`));
page.on("dialog", (d) => {
  problems.push(`dialog: ${d.message()}`);
  d.dismiss();
});
// Credentials may go to the server only.
const own = [new URL(url).origin, new URL(hostile).origin];
page.on("request", (r) => {
  const u = new URL(r.url());
  if (!["http:", "https:"].includes(u.protocol) || own.includes(u.origin)) return;
  const fields = `${u.search.slice(1)}&${r.postData() || ""}`.split("&");
  if (fields.some((kv) => /^(t|s|p|apiKey)=/.test(kv))) {
    problems.push(`credentials to ${u.origin}: ${u.pathname}`);
  }
});

/** What the server's payloads did on the page so far. */
async function check(where) {
  const found = await page.evaluate(() => ({
    hostile: window.__hostile,
    csp: window.__csp,
    links: [...document.querySelectorAll("a[href], img[src], audio[src], iframe, object, embed")]
      .map((e) => e.getAttribute("href") || e.getAttribute("src") || e.tagName)
      .filter((h) => h && !/^(https?:|#|\/|blob:|data:image\/|[\w.-]+\.(svg|png|webmanifest)$)/.test(h)),
  }));
  if (found.hostile) throw new Error(`a payload ran ${found.hostile} times`);
  if (found.csp.length) throw new Error(`CSP: ${found.csp.join(", ")}`);
  if (found.links.length) throw new Error(`links: ${found.links.join(", ")}`);
  if (problems.length) throw new Error(problems.join("; "));
  void where;
}

async function visit(hash, selector = "main") {
  await page.evaluate((h) => {
    location.hash = h;
  }, hash);
  await page.waitForFunction((h) => location.hash === h, hash);
  await page.waitForSelector(selector, { timeout: 15000 });
  // what the page loads after it shows
  await page.waitForTimeout(1500);
  await check(hash);
}

await step("log in", async () => {
  await page.goto(url + "#/login");
  await page.fill("#url", server);
  await page.fill("#user", "alice");
  await page.fill("#password", "secret");
  await page.click("#login");
  await page.waitForSelector(".grid .card", { timeout: 20000 });
  await check("home");
});

await step("the payloads show as text", async () => {
  await visit("#/album/album-0", "main h1");
  const text = await page.textContent("main");
  for (const shown of ["clipboard", "<script>", "onerror="]) {
    if (!text.includes(shown)) throw new Error(`"${shown}" is not on the page`);
  }
});

await step("a payload that ran would be found", async () => {
  await page.evaluate(() => {
    window.__hostile = 1;
  });
  const caught = await check("self-test").then(
    () => false,
    () => true,
  );
  await page.evaluate(() => {
    delete window.__hostile;
  });
  if (!caught) throw new Error("check() missed window.__hostile");
});

for (const [hash, selector] of [
  ["#/albums/newest", ".grid .card"],
  ["#/artists", "main"],
  ["#/artist/artist-0", "main h1"],
  ["#/album/album-0", "main h1"],
  ["#/songs", "main"],
  ["#/songs/favorites", "main"],
  ["#/genres", "main"],
  ["#/playlists", "main"],
  ["#/playlist/playlist-0", "main h1"],
  ["#/radio", "main"],
  ["#/search/x", "main"],
  ["#/shares", "main"],
  ["#/more", "main"],
  ["#/settings", "main"],
]) {
  await step(`page ${hash}`, () => visit(hash, selector));
}

await step("play a song, its lyrics and the queue", async () => {
  await visit("#/album/album-0", "main h1");
  await page.click("main .actions-row button >> nth=0");
  await page.waitForSelector(".player .title", { timeout: 15000 });
  await page.waitForTimeout(2000);
  await check("playing");
  await visit("#/lyrics");
  await visit("#/queue");
  await visit("#/now");
  const title = await page.title();
  if (/[\u0000-\u001f\u007f-\u009f]/.test(title)) throw new Error(`title: ${JSON.stringify(title)}`);
});

await browser.close();
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
