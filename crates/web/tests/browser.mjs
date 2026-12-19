// SPDX-License-Identifier: GPL-3.0-only
// End-to-end test of the web player in a real browser against real servers.
//
//   node crates/web/tests/browser.mjs <player URL> [chromium|firefox|webkit] [--mobile]
//
// Servers come from INFRASONIC_E2E_SERVERS ("navidrome=http://...;gonic=http://..."), as set
// by scripts/e2e-servers.sh; the user is admin/admin. The player must be served from
// 127.0.0.1 or localhost (no service worker there), or from a LAN address over plain HTTP
// (no service worker and no AudioWorklet there).
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const playwright = require("playwright");

const [url, engine = "chromium", ...flags] = process.argv.slice(2);
const mobile = flags.includes("--mobile");
const servers = (process.env.INFRASONIC_E2E_SERVERS || "")
  .split(";")
  .filter(Boolean)
  .map((s) => s.split("="));
if (!url || servers.length === 0) {
  console.error("usage: INFRASONIC_E2E_SERVERS=... node browser.mjs <url> [browser] [--mobile]");
  process.exit(2);
}

const launch = {
  // WebGPU for the visualizer, on SwiftShader where the runner has no GPU. Without Vulkan for
  // the compositor too, headless Chromium loses the device at the first frame on a canvas.
  chromium: {
    args: [
      "--autoplay-policy=no-user-gesture-required",
      "--enable-unsafe-webgpu",
      "--use-webgpu-adapter=swiftshader",
      "--use-angle=vulkan",
      "--enable-features=Vulkan",
      "--use-vulkan=swiftshader",
    ],
  },
  firefox: { firefoxUserPrefs: { "media.autoplay.default": 0, "media.autoplay.block-webaudio": false } },
  webkit: {},
}[engine];
const browser = await playwright[engine].launch(launch);
const context = await browser.newContext(
  mobile ? { ...playwright.devices["Pixel 7"] } : { viewport: { width: 1280, height: 860 } },
);

let failed = 0;
const errors = [];

async function step(name, fn) {
  const t0 = Date.now();
  try {
    await fn();
    console.log(`  ok   ${name} (${Date.now() - t0} ms)`);
  } catch (e) {
    failed++;
    // the first line, and the call log's first line, which names the selector
    const lines = String(e.message || e).split("\n");
    const call = lines.find((l) => /waiting for|locator/.test(l));
    console.log(`  FAIL ${name}: ${lines[0]}${call ? ` (${call.trim()})` : ""}`);
  }
}

/** Seconds shown in the player bar. */
async function position(page) {
  const text = (await page.textContent("#position")) || "0:00";
  return text.split(":").reduce((acc, x) => acc * 60 + Number(x), 0);
}

async function waitPlaying(page, beyond = 1, timeout = 30000) {
  await waitPlayingInner(page, beyond, timeout).catch(async (e) => {
    const state = await page.evaluate(() => ({
      position: document.querySelector("#position")?.textContent,
      button: document.querySelector("#play svg")?.dataset.icon,
      title: document.querySelector(".player .title")?.textContent,
      toast: document.querySelector(".toast")?.textContent,
    }));
    throw new Error(`not playing: ${JSON.stringify(state)} (${String(e.message).split("\n")[0]})`);
  });
}

async function waitPlayingInner(page, beyond, timeout) {
  await page.waitForFunction(
    (s) => {
      const t = document.querySelector("#position")?.textContent || "0:00";
      const secs = t.split(":").reduce((a, x) => a * 60 + Number(x), 0);
      return secs >= s && document.querySelector("#play svg")?.dataset.icon === "Pause";
    },
    beyond,
    { timeout },
  );
}

/** Pixels of the visualizer's picture that are not (almost) black, without the controls over it. */
async function lit(page, locator) {
  const over = ".vis-page > :not(.vis-host)";
  await page.$$eval(over, (els) => els.forEach((e) => { e.style.visibility = "hidden"; }));
  const png = (await locator.screenshot()).toString("base64");
  await page.$$eval(over, (els) => els.forEach((e) => { e.style.visibility = ""; }));
  return page.evaluate(async (b64) => {
    const img = new Image();
    img.src = "data:image/png;base64," + b64;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext("2d");
    g.drawImage(img, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i] + d[i + 1] + d[i + 2] > 60) n++;
    return n;
  }, png);
}

/**
 * Wait until the visualizer's picture is lit. The first frames on SwiftShader wait for its shaders
 * to compile, which on a busy runner takes a while; a preset that stays dark makes way for the next.
 */
async function waitLit(page) {
  const host = page.locator(".vis-page .vis-host");
  const deadline = Date.now() + 90000;
  let another = Date.now() + 15000;
  while ((await lit(page, host)) < 100) {
    if (Date.now() > deadline) {
      const why = await page.evaluate(() => document.querySelector(".vis-message")?.textContent);
      const shown = await page.textContent(".vis-name span");
      throw new Error(`the picture stays black (${shown})${why ? `: ${why}` : ""}`);
    }
    if (Date.now() > another) {
      await page.keyboard.press(".");
      another += 15000;
    }
    await page.waitForTimeout(500);
  }
}

async function nowPlaying(page) {
  return (await page.textContent(".player .title")) || "";
}

/** Sine Studies (3 × 4 s) playing from its first song. */
async function playAlbum(page) {
  await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
  await page.click('.grid .card .name:text("Sine Studies")');
  await page.waitForSelector("table.songs tr");
  await page.click(".actions-row button.primary");
  await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("Low A"));
  await waitPlaying(page, 1);
}

// A control of the player: below 1024 px most of them are on the player's own page, which the
// small player bar opens.
async function clickPlayer(page, selector) {
  if (await page.isVisible(".player .open-player")) {
    await page.click(".player .open-player");
    await page.waitForSelector(".player.sheet");
  }
  await page.click(`.player ${selector}`);
}

// Queue and lyrics belong to the player, everything else to the sidebar.
const inPlayer = { "#/queue": "Queue", "#/lyrics": "Lyrics" };

async function clickNav(page, hash) {
  if (inPlayer[hash]) {
    await clickPlayer(page, `button:has(svg[data-icon=${inPlayer[hash]}])`);
  } else if (mobile) {
    await page.evaluate((h) => { location.hash = h; }, hash);
  } else {
    // the rail's Albums link is in the page too, hidden
    await page.click(`.sidebar a[href="${hash}"]:visible`);
  }
}

// A group of the settings, as its link beside the page opens it.
async function settings(page, group) {
  await clickNav(page, "#/settings");
  await page.click(`.groups a[href="#/settings/${group}"]`);
  await page.waitForSelector(`.groups a.active[href="#/settings/${group}"]`);
}

// The error report as Settings › Troubleshooting downloads it.
async function errorReport(page) {
  await settings(page, "troubleshooting");
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.click("button:has-text('Export error report')"),
  ]);
  return { name: download.suggestedFilename(), text: require("node:fs").readFileSync(await download.path(), "utf8") };
}

for (const [name, server] of servers) {
  console.log(`${engine}${mobile ? " (mobile)" : ""} against ${name}`);
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(`${name}: pageerror: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(`${name}: console: ${m.text()}`);
  });
  page.on("dialog", (d) => d.accept());

  await step("log in", async () => {
    await page.goto(url + "#/login");
    await page.fill("#url", server);
    await page.fill("#user", "admin");
    await page.fill("#password", "admin");
    await page.click("#login");
    await page.waitForSelector(".grid .card", { timeout: 20000 });
  });

  await step("password is not stored", async () => {
    const stored = JSON.parse(await page.evaluate(() => localStorage.getItem("infrasonic.profiles")));
    if (!stored?.list?.length) throw new Error("no profile saved");
    for (const p of stored.list) {
      for (const [k, v] of Object.entries(p)) {
        if (k !== "username" && v === "admin") throw new Error(`password stored as ${k}`);
      }
    }
  });

  await step("album lists in the sidebar", async () => {
    // a phone has them as chips above the albums
    const lists = mobile ? ".list-chips" : ".sidebar";
    await page.click(`${lists} a[href="#/albums/newest"]:visible`);
    await page.waitForSelector(`${lists} a.active[href="#/albums/newest"]:visible`);
    await page.click(`${lists} a[href="#/albums/alphabeticalByName"]:visible`);
    await page.waitForFunction(() => location.hash === "#/albums/alphabeticalByName");
    // The grid of the previous tab may still show for a moment.
    await page.waitForFunction(() => {
      const names = [...document.querySelectorAll(".grid .card .name")].map((e) => e.textContent);
      const sorted = [...names].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }));
      return names.length >= 3 && JSON.stringify(names) === JSON.stringify(sorted);
    }, null, { timeout: 10000 });
  });

  await step("back to an album list where it was left", async () => {
    const size = page.viewportSize();
    // small enough that the test music's albums scroll
    await page.setViewportSize({ width: size.width, height: 360 });
    await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
    await page.waitForSelector(".grid .card");
    const top = await page.evaluate(async () => {
      const main = document.querySelector("main");
      main.scrollTop = main.scrollHeight;
      await new Promise((r) => main.addEventListener("scroll", r, { once: true }));
      return main.scrollTop;
    });
    if (top < 20) throw new Error(`the list does not scroll (${top})`);
    // clicked in the page, so that nothing scrolls the card into view first
    await page.evaluate(() => [...document.querySelectorAll(".grid .card a.name")].pop().click());
    await page.waitForSelector("table.songs tbody tr");
    // a new page starts at the top
    await page.waitForFunction(() => document.querySelector("main").scrollTop === 0, null, { timeout: 10000 })
      .catch(async () => {
        throw new Error(`album page scrolled to ${await page.evaluate(() => document.querySelector("main").scrollTop)}`);
      });
    await page.click("a.back");
    await page.waitForFunction((t) => Math.abs(document.querySelector("main").scrollTop - t) < 2, top, { timeout: 10000 })
      .catch(async () => {
        const at = await page.evaluate(() => [location.hash, document.querySelector("main").scrollTop, document.querySelector("main").scrollHeight]);
        throw new Error(`back at ${at.join(", ")} instead of scrolled to ${top}`);
      });
    await page.setViewportSize(size);
  });

  await step("songs and genres", async () => {
    await clickNav(page, "#/songs");
    await page.waitForFunction(() => document.querySelectorAll("table.songs tbody tr").length >= 9);
    await clickNav(page, "#/genres");
    await page.click(".rows li a >> nth=0");
    await page.waitForFunction(() => location.hash.startsWith("#/genre/"));
    await page.waitForSelector(".grid .card");
    await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
  });

  await step("album page plays through the engine", async () => {
    await page.click('.grid .card .name:text("Sine Studies")');
    await page.waitForSelector("table.songs tr");
    await page.click(".actions-row button.primary");
    await waitPlaying(page, 2);
    const title = await nowPlaying(page);
    if (!title.includes("Low A")) throw new Error(`playing "${title}"`);
  });

  // The visualizer: WebGPU in Chromium (SwiftShader on the runner); Firefox and WebKit on
  // Linux have none, and over plain HTTP no browser offers it.
  const gpu = await page.evaluate(() => isSecureContext && !!navigator.gpu);
  if (engine === "chromium" && gpu) {
    await step("visualizer renders presets from what plays", async () => {
      await page.keyboard.press("v");
      await page.waitForFunction(() => location.hash === "#/visualizer");
      await page.waitForSelector(".vis-page canvas");
      // a preset (or scene) on screen, its name in the bar
      await page.waitForFunction(() => {
        const n = document.querySelector(".vis-name span")?.textContent;
        return n && n !== "Visualizer";
      }, null, { timeout: 60000 });
      await waitLit(page);
      const first = await page.textContent(".vis-name span");
      await page.keyboard.press(".");
      await page.waitForFunction((f) => document.querySelector(".vis-name span")?.textContent !== f, first, { timeout: 20000 });
    });

    await step("visualizer: a lost graphics device is opened again", async () => {
      const worker = page.workers().find((w) => w.url().endsWith("/visualizer.js"));
      if (!worker) throw new Error("no visualizer worker");
      const shown = await page.textContent(".vis-name span");
      const reopened = page.waitForEvent("console", {
        predicate: (m) => m.text().includes("opening the graphics again"),
        timeout: 30000,
      });
      // The next frame loses the device, as a restart of the browser's GPU process would.
      await worker.evaluate(() => {
        const create = GPUDevice.prototype.createCommandEncoder;
        GPUDevice.prototype.createCommandEncoder = function (...args) {
          GPUDevice.prototype.createCommandEncoder = create;
          this.destroy();
          return create.apply(this, args);
        };
      });
      await reopened;
      // another preset on a new device, without asking for a reload
      await page.waitForFunction((s) => {
        const n = document.querySelector(".vis-name span")?.textContent;
        return n && n !== s && n !== "Visualizer";
      }, shown, { timeout: 60000 });
      await waitLit(page);
      // An error after the reopen fails the step; the note that Auto measures the new device
      // anew may stand beside a lit picture and is no error.
      const why = await page.evaluate(() => document.querySelector(".vis-error")?.textContent);
      if (why) throw new Error(why);
    });

    await step("visualizer: favorite and skip a preset, hold it", async () => {
      await page.click(".vis-bar .star");
      await page.waitForSelector(".vis-bar .star.on");
      const lib = () => page.evaluate(() => JSON.parse(localStorage.getItem("infrasonic.presets") || "{}"));
      if (!(await lib()).favorites?.length) throw new Error("no favorite stored");
      await page.keyboard.press("h");
      await page.waitForSelector(".vis-name svg[data-icon=Lock]");
      await page.keyboard.press("h");
      await page.waitForSelector(".vis-name svg[data-icon=Lock]", { state: "detached" });
      const shown = await page.textContent(".vis-name span");
      await page.click(".vis-bar button:has(svg[data-icon=Ban])");
      await page.waitForFunction((s) => document.querySelector(".vis-name span")?.textContent !== s, shown, { timeout: 20000 });
      await page.click(".vis-note button");
      if ((await lib()).skipped?.length) throw new Error("undo kept the preset skipped");
    });

    await step("visualizer: preset sheet, scenes and the preset browser", async () => {
      await page.click(".vis-name");
      await page.waitForSelector(".dialog.sheet");
      // Built-in plays from the next preset on, which one picks from the sheet's list.
      await page.selectOption(".dialog.sheet select:not(.vis-add)", "builtin");
      await page.waitForFunction(() => document.querySelectorAll(".dialog.sheet .vis-row").length === 2);
      await page.click(".dialog.sheet .vis-row:nth-child(2) button");
      await page.waitForFunction(() => document.querySelector(".dialog.sheet h2")?.textContent === "Spectrum waterfall", null, { timeout: 20000 });
      await page.waitForSelector(".dialog.sheet .chip.scheme");
      await page.click(".dialog.sheet .chip:text('Fast')");
      await page.waitForSelector(".dialog.sheet .chip.on:text('Fast')");
      await page.selectOption(".dialog.sheet select:not(.vis-add)", "all");
      await page.click(".dialog.sheet button:text('Manage presets and lists')");
      await page.waitForFunction(() => location.hash === "#/presets");
      await page.waitForSelector(".vis-list .vis-row");
      await page.fill("#vis-search", "zzz-no-such-preset");
      await page.waitForSelector("text=No presets found");
      await page.click(".tabs a:text('Lists')");
      await page.fill("form.row input", "e2e list");
      await page.click("form.row button[type=submit]");
      await page.waitForSelector(".vis-row:has-text('e2e list')");
      await page.locator(".vis-row", { hasText: "e2e list" }).locator("button:has(svg[data-icon=Delete])").click();
      await page.waitForSelector(".vis-row:has-text('e2e list')", { state: "detached" });
    });

    await step("visualizer in the cover of the player bar", async () => {
      // The steps above can outlast the album while SwiftShader compiles its shaders.
      await playAlbum(page);
      await page.evaluate(() => { location.hash = "#/visualizer"; });
      await page.click(".vis-bar button:has(svg[data-icon=Minimize])");
      await page.waitForFunction(() => location.hash !== "#/visualizer");
      await page.waitForSelector(".player .vis-thumb canvas", { timeout: 60000 }).catch(async (e) => {
        const bar = await page.evaluate(() => `${location.hash} ${document.querySelector(".player .track")?.innerHTML.slice(0, 200)}`);
        throw new Error(`${e.message.split("\n")[0]} ${bar}`);
      });
      // while the cover shows it, the error report has the presets with their frame rates
      for (let tries = 1; ; tries++) {
        const { text } = await errorReport(page);
        const table = text.split("== Visualizer: presets, slowest first ==\n")[1].split("\n== Log ==")[0];
        if (table.trim().split("\n").length > 1) break;
        if (tries === 30) throw new Error(`no presets in the report:\n${table}`);
        await page.waitForTimeout(1000);
      }
      await clickPlayer(page, ".vis-thumb");
      await page.waitForSelector(".vis-page canvas");
      await page.click(".vis-bar button:has(svg[data-icon=Close])");
      await page.waitForSelector(".player .vis-thumb", { state: "detached" });
    });

    if (name === servers[0][0]) {
      await step("visualizer: a ZIP of presets added and removed", async () => {
        const zip = await page.evaluate(async () => {
          const b = new Uint8Array(await (await fetch("visualizer/starter.zip")).arrayBuffer());
          return Array.from(b);
        });
        await settings(page, "visualizer");
        await page.setInputFiles("label.file input", { name: "mine.zip", mimeType: "application/zip", buffer: Buffer.from(zip) });
        await page.waitForSelector("text=24 presets added.", { timeout: 30000 });
        await page.locator(".pick li", { hasText: "mine.zip" }).locator("button").click();
        await page.waitForSelector(".pick li:has-text('mine.zip')", { state: "detached" });
        // what is not an archive is refused, saying why in the page's language
        await page.setInputFiles("label.file input", { name: "notes.zip", mimeType: "application/zip", buffer: Buffer.from("no archive, only some text in a file") });
        await page.waitForSelector("text=Could not add the presets: the file is damaged or not a collection of presets.", { timeout: 30000 });
      });

      await step("visualizer: a change the browser cannot keep is reported", async () => {
        // fill the page's storage to the last byte, so that the preset library no longer fits
        await page.evaluate(() => {
          for (let size = 1 << 20; size >= 1; size >>= 1) {
            for (let i = 0; ; i++) {
              try { localStorage.setItem(`fill-${size}-${i}`, "x".repeat(size)); } catch { break; }
            }
          }
        });
        await page.evaluate(() => { location.hash = "#/presets"; });
        const star = page.locator(".vis-list .vis-row button.star").first();
        await star.click();
        await page.waitForSelector(".toast:has-text('Could not keep the change')");
        await page.evaluate(() => {
          for (const k of Object.keys(localStorage).filter((k) => k.startsWith("fill-"))) localStorage.removeItem(k);
        });
        await star.click();
        await settings(page, "visualizer");
      });

      const offered = await page.evaluate(async () => (await fetch("visualizer/lactea-presets.json")).ok);
      if (offered) {
        await step("visualizer: the full collection, downloaded and checked", async () => {
          await page.click("button:has-text('Download the full collection')");
          await page.waitForSelector("text=Full collection: version", { timeout: 300000 });
          await page.waitForFunction(() => /^[0-9]{4,} presets$/.test(
            [...document.querySelectorAll(".group p.muted")].map((p) => p.textContent).find((t) => / presets$/.test(t)) || ""),
          null, { timeout: 60000 });
          await page.click("button:has-text('Remove the full collection')");
          await page.waitForSelector("button:has-text('Download the full collection')");
        });
      }
    }
    // back to where the tests below expect to be: the album playing from its first song
    await playAlbum(page);
  } else {
    await step("no visualizer without WebGPU", async () => {
      const button = await page.$(".player button:has(svg[data-icon=Visualizer])");
      if (button && !gpu) throw new Error("visualizer offered without WebGPU");
    });
  }

  await step("pause, resume and seek", async () => {
    await page.keyboard.press("Space");
    await page.waitForFunction(() => document.querySelector("#play svg")?.dataset.icon === "Play");
    const p0 = await position(page);
    await page.waitForTimeout(1200);
    if ((await position(page)) !== p0) throw new Error("position moved while paused");
    await page.keyboard.press("Space");
    await waitPlaying(page, p0);
  });

  if (!mobile) {
    await step("mouse wheel over the volume slider", async () => {
      const vol = () => page.$eval(".player .vol input", (e) => Number(e.value));
      const v0 = await vol();
      await page.hover(".player .vol input");
      await page.mouse.wheel(0, 100);
      await page.waitForFunction((v) => Number(document.querySelector(".player .vol input").value) === v, Math.max(0, v0 - 5));
      await page.mouse.wheel(0, -100);
      await page.waitForFunction((v) => Number(document.querySelector(".player .vol input").value) === v, v0);
      if (await page.evaluate(() => document.scrollingElement.scrollTop) !== 0) throw new Error("the page scrolled");
    });
  }

  await step("next song (gapless queue)", async () => {
    await page.keyboard.press("Shift+ArrowRight");
    await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("Middle A"));
    const p = await position(page);
    if (p > 2) throw new Error(`new song starts at ${p} s`);
    await waitPlaying(page, 1);
  });

  await step("double click on a song row plays it", async () => {
    await page.dblclick("table.songs tr:nth-child(3) .dur");
    await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("High A"));
    await waitPlaying(page, 1);
  });

  await step("every format plays through the engine", async () => {
    await page.evaluate(() => { location.hash = "#/search/Song"; });
    await page.waitForFunction(() => document.querySelectorAll("table.songs tr").length >= 4);
    const titles = await page.$$eval("table.songs .title > a", (e) => e.map((x) => x.textContent));
    const formats = titles.filter((t) => / Song$/.test(t));
    if (formats.length !== 4) throw new Error(`songs: ${titles}`);
    await page.click(`table.songs .title > a:text-is("${titles[0]}")`);
    for (let i = 0; i < titles.length; i++) {
      await page.waitForFunction((t) => document.querySelector(".player .title")?.textContent === t, titles[i]);
      await waitPlaying(page, 1);
      if (i + 1 < titles.length) await page.keyboard.press("Shift+ArrowRight");
    }
  });

  await step("queue shows the album and moves songs", async () => {
    await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
    await page.click('.grid .card .name:text("Sine Studies")');
    await page.waitForSelector("table.songs tr");
    await page.click("table.songs tr:nth-child(2) .title > a");
    await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("Middle A"));
    await clickNav(page, "#/queue");
    await page.waitForSelector("table.songs tr");
    const rows = await page.$$eval("table.songs tr .title > a", (els) => els.map((e) => e.textContent));
    if (rows.length !== 3) throw new Error(`queue has ${rows.length} rows`);
    await page.click("table.songs tr:nth-child(3) button:has(svg[data-icon=Up])");
    await page.waitForFunction(() =>
      document.querySelectorAll("table.songs tr .title > a")[1]?.textContent.includes("High A"));
    // A double click on a row of the queue plays that song.
    await page.dblclick("table.songs tr:nth-child(1) .dur");
    await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("Low A"));
    await page.dblclick("table.songs tr:nth-child(3) .dur");
    await page.waitForFunction(() => document.querySelector(".player .title")?.textContent.includes("Middle A"));
  });

  await step("star the playing song (l) and see it in favorites", async () => {
    await page.keyboard.press("l");
    await page.waitForSelector(".player .star.on", { state: "attached" });
    await clickNav(page, "#/songs");
    await page.selectOption(".page-head select", "favorites");
    await page.waitForFunction(() => location.hash === "#/songs/favorites");
    await page.waitForSelector("table.songs tbody tr");
    const t = await page.textContent("table.songs");
    if (!t.includes("Middle A")) throw new Error("starred song missing");
    await page.keyboard.press("l");
    await page.waitForSelector(".player .star:not(.on)", { state: "attached" });
  });

  await step("artist page", async () => {
    await clickPlayer(page, ".artist");
    await page.waitForSelector(".head h1");
    const h = await page.textContent(".head h1");
    if (!h.includes("Infrasonic Test Ensemble")) throw new Error(`artist page shows ${h}`);
    await page.waitForSelector(".grid .card");
  });

  await step("search", async () => {
    if (mobile) {
      await page.evaluate(() => { location.hash = "#/search/Vorbis"; });
    } else {
      await page.fill("#search", "Vorbis");
      await page.press("#search", "Enter");
    }
    await page.waitForSelector("table.songs tr");
    if (!(await page.textContent("table.songs")).includes("Vorbis Song")) throw new Error("no hit");
  });

  await step("playlist: create, add songs, reorder, delete", async () => {
    await clickNav(page, "#/playlists");
    const pl = `e2e ${engine} ${Date.now()}`;
    await page.fill("form.row input", pl);
    await page.click("form.row button[type=submit]");
    await page.waitForSelector(`.card .name:text("${pl}")`);
    await page.evaluate(() => { location.hash = "#/search/Song"; });
    await page.waitForSelector("table.songs tr");
    for (const n of [1, 2]) {
      await page.click(`table.songs tbody tr:nth-child(${n}) .more-btn`);
      await page.click(".menu button:has(svg[data-icon=AddToPlaylist])");
      await page.click(`.dialog .pick button:text("${pl}")`);
      await page.waitForSelector(".dialog", { state: "detached" });
    }
    await clickNav(page, "#/playlists");
    await page.click(`.card .name:text("${pl}")`);
    await page.waitForSelector("table.songs tr:nth-child(2)");
    const before = await page.$$eval("table.songs .title > a", (e) => e.map((x) => x.textContent));
    if (!mobile) {
      await page.dragAndDrop("table.songs tr:nth-child(2)", "table.songs tr:nth-child(1)");
      await page.waitForFunction((first) =>
        document.querySelector("table.songs .title > a")?.textContent === first, before[1]);
    }
    await page.click(".head .more-btn");
    await page.click(".menu button:has(svg[data-icon=Delete])");
    await page.waitForFunction(() => location.hash === "#/playlists");
  });

  await step("lyrics page", async () => {
    await clickNav(page, "#/lyrics");
    await page.waitForSelector("main h1");
    await page.waitForFunction(() => !document.querySelector("main").textContent.includes("…"), null, { timeout: 15000 });
  });

  await step("internet radio: add and remove a station", async () => {
    await clickNav(page, "#/radio");
    const n = `e2e station ${engine}`;
    await page.fill("form.stack input >> nth=0", n);
    await page.fill("form.stack input >> nth=1", "https://radio.example.org/stream");
    await page.click("form.stack button[type=submit]");
    const row = page.locator("table.songs tr", { hasText: n });
    await row.waitFor();
    await row.locator('button:has(svg[data-icon=Remove])').click();
    await row.waitFor({ state: "detached" });
  });

  if (name === "navidrome") {
    await step("share an album", async () => {
      await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
      await page.click('.grid .card .name:text("Sine Studies")');
      await page.click(".head .more-btn");
      await page.click(".menu button:has(svg[data-icon=Share])");
      await page.waitForSelector(".toast");
      await clickNav(page, "#/shares");
      const row = page.locator("table.songs tr", { hasText: "Sine Studies" });
      await row.waitFor();
      await row.locator('button:has(svg[data-icon=Remove])').click();
      await row.waitFor({ state: "detached" });
    });
  }

  if (!(await page.evaluate(() => isSecureContext))) {
    // Plain HTTP in a home network: no AudioWorklet, so the page must have fallen back.
    await step("plain HTTP falls back to the audio element", async () => {
      await clickNav(page, "#/settings");
      await page.waitForSelector(".hint.warn");
      const t = await page.textContent("main");
      if (!t.includes("audio element")) throw new Error("engine still active");
    });
  }

  await step("browser backend (audio element) plays", async () => {
    await clickNav(page, "#/settings");
    await page.selectOption("#backend", "element");
    await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
    await page.click('.grid .card .name:text("Black Album")');
    await page.waitForSelector("table.songs tr");
    await page.click(".actions-row button.primary");
    await waitPlaying(page, 2);
    await clickNav(page, "#/settings");
    await page.waitForFunction(() => document.querySelector("main").textContent.includes("audio element") ||
      document.querySelector("main").textContent.includes("Audio-Element"));
    await page.selectOption("#backend", "auto");
  });

  await step("settings: search, theme, equalizer and the sidebar's sections", async () => {
    await clickNav(page, "#/settings");
    // the search finds a setting in another group
    await page.fill(".groups input", "crossf");
    await page.waitForSelector(".group h2.found-in:has-text('Playback')");
    await page.waitForSelector(".group .setting .name:text-is('Crossfade')");
    await page.fill(".groups input", "");
    await settings(page, "appearance");
    await page.click(".segmented button:has-text('Black')");
    await page.waitForFunction(() => document.documentElement.dataset.theme === "black");
    await page.click(".segmented button:has-text('System')");
    // a section switched off leaves the sidebar; ↑ on its handle moves it up
    const genres = page.locator(".nav-row", { hasText: "Genres" }).locator(".switch");
    await genres.click();
    await page.waitForSelector('.sidebar a[href="#/genres"]', { state: "detached" });
    await genres.click();
    await page.waitForSelector('.sidebar a[href="#/genres"]', { state: "attached" });
    const order = () => page.$$eval(".nav-row .name", (n) => n.map((e) => e.textContent));
    const before = await order();
    await page.focus("#grip-Songs");
    await page.keyboard.press("ArrowUp");
    await page.waitForFunction((b) => document.querySelectorAll(".nav-row .name")[b.indexOf("Songs") - 1]?.textContent === "Songs", before);
    // the handle keeps the focus, for the next key
    await page.waitForFunction(() => document.activeElement?.id === "grip-Songs");
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction((b) => [...document.querySelectorAll(".nav-row .name")].map((e) => e.textContent).join() === b.join(), before);
    // the equalizer's bands show when it is on, and it stays on after a reload
    await settings(page, "playback");
    await page.click(".setting:has-text('Equalizer on') .switch");
    // the preamp and ten bands
    await page.waitForFunction(() => document.querySelectorAll(".eq .band").length === 11);
    // Firefox may hold the load event for the audio element of the step before
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.waitForSelector(".eq .band");
    await page.click(".setting:has-text('Equalizer on') .switch");
    await page.waitForSelector(".eq", { state: "detached" });
    // the player bar opens it straight away
    await clickNav(page, "#/albums/alphabeticalByName");
    await clickPlayer(page, "button[aria-label=Equalizer]");
    await page.waitForSelector("#equalizer");
  });

  if (!mobile) {
    await step("three widths: sidebar, rail and bottom bar; the player's own page", async () => {
      const size = page.viewportSize();
      const shots = process.env.INFRASONIC_SCREENSHOTS;
      const shown = (sel) => page.isVisible(sel);
      // dark and light, for the pull request (the artifact web-screenshots in CI)
      const shoot = async (what) => {
        if (!shots) return;
        for (const colorScheme of ["dark", "light"]) {
          await page.emulateMedia({ colorScheme });
          await page.screenshot({ path: `${shots}/${name}-${what}-${colorScheme}.png` });
        }
        await page.emulateMedia({ colorScheme: null });
      };
      // the page stays as it is while the window changes: nothing is drawn again
      await clickNav(page, "#/albums/alphabeticalByName");
      await page.waitForSelector(".grid .card");
      await page.evaluate(() => { document.querySelector(".grid .card").dataset.kept = "yes"; });
      for (const [width, height, kind] of [[1280, 860, "expanded"], [800, 1000, "medium"], [390, 844, "compact"]]) {
        await page.setViewportSize({ width, height });
        if (!(await page.$(".grid .card[data-kept=yes]"))) throw new Error(`${kind}: the albums were drawn again`);
        const want = {
          expanded: { ".sidebar .sub": true, ".sidebar .rail-only": false, ".list-chips": false, ".bottombar": false, ".player .seek": true },
          medium: { ".sidebar .sub": false, ".sidebar .rail-only": true, ".list-chips": true, ".bottombar": false, ".player .seek": false },
          compact: { ".sidebar": false, ".topbar": true, ".list-chips": true, ".bottombar": true, ".player .seek": false },
        }[kind];
        for (const [sel, on] of Object.entries(want)) {
          if ((await shown(sel)) !== on) throw new Error(`${kind}: ${sel} ${on ? "missing" : "shown"}`);
        }
        await shoot(`${kind}-albums`);
        if (kind !== "expanded") {
          await page.click(".player .open-player");
          await page.waitForSelector(".player.sheet .seek", { state: "visible" });
          await shoot(`${kind}-player`);
          await page.click(".player .sheet-top button");
          await page.waitForSelector(".player:not(.sheet)");
          // back on the albums, drawn anew
          await page.waitForSelector(".grid .card");
          await page.evaluate(() => { document.querySelector(".grid .card").dataset.kept = "yes"; });
        }
      }
      // a phone on its side: the cover beside the controls
      await page.setViewportSize({ width: 844, height: 390 });
      await page.click(".player .open-player");
      // failed twice in CI without a trace (2026-12-14): say what the page showed instead
      if (!(await page.waitForSelector(".player.sheet .now", { timeout: 10000 }).catch(() => null))) {
        const seen = await page.evaluate(() => {
          const b = document.querySelector(".player .open-player")?.getBoundingClientRect();
          const hit = b && document.elementFromPoint(b.x + b.width / 2, b.y + b.height / 2);
          return {
            hash: location.hash,
            sheet: !!document.querySelector(".player.sheet"),
            track: !!document.querySelector(".player .now"),
            toast: document.querySelector(".toast")?.textContent ?? null,
            hit: hit ? `${hit.tagName.toLowerCase()}.${hit.className}` : null,
          };
        });
        throw new Error(`landscape: the player did not open: ${JSON.stringify(seen)}`);
      }
      const [cover, now] = await Promise.all([".player.sheet .thumb", ".player.sheet .now"].map((s) => page.locator(s).boundingBox()));
      if (!(cover && now && now.x > cover.x + cover.width)) throw new Error(`landscape: title at ${now?.x}, cover ends at ${cover && cover.x + cover.width}`);
      await shoot("landscape-player");
      await page.click(".player .sheet-top button");
      await page.setViewportSize(size);
    });
  }

  await step("German texts", async () => {
    await page.evaluate(() => { location.hash = "#/settings/appearance"; });
    await page.selectOption("#language", "de");
    await page.waitForFunction(() => document.querySelector("main h1")?.textContent === "Darstellung", null, { timeout: 20000 });
    await page.selectOption("#language", "en");
    await page.waitForFunction(() => document.querySelector("main h1")?.textContent === "Appearance", null, { timeout: 20000 });
  });

  await step("reload keeps the login", async () => {
    await page.reload();
    await page.waitForSelector(".layout");
  });

  await step("error report: what went wrong before a reload", async () => {
    await page.evaluate(() => { location.hash = "#/album/no-such-album"; });
    const problem = (await page.textContent(".toast.error", { timeout: 20000 })).trim();
    // kept in the browser a moment later
    await page.waitForFunction((p) => JSON.parse(localStorage.getItem("infrasonic.log") || "[]")
      .some((l) => l.message === p), problem, { timeout: 10000 });
    await page.reload();
    await page.waitForSelector(".layout");
    const { name, text } = await errorReport(page);
    if (!/^infrasonic-report-[0-9-]+\.txt$/.test(name)) throw new Error(`file name ${name}`);
    const parts = ["infrasonic error report", "App: infrasonic", "Server: ", "== Log ==", `WARN  infrasonic_web: ${problem}`];
    for (const part of parts) {
      if (!text.includes(part)) throw new Error(`no "${part}" in the report:\n${text.slice(0, 3000)}`);
    }
  });

  // A page opened before a deployment meets the workers of the next one: it reloads once while
  // nothing plays, and should that bring the old page again, it says so instead of reloading over
  // and over; while music plays it only says so. Once, against the first server; only where the
  // engine plays (not over plain HTTP on the LAN).
  if (name === servers[0][0] && await page.evaluate(() => window.isSecureContext && "AudioWorkletNode" in window)) {
    const stale = (opening, build) => `self.onmessage = (e) => {
      const m = JSON.parse(typeof e.data === "string" ? e.data : e.data.msg);
      if (m.t === "${opening}") self.postMessage(JSON.stringify({ t: "Stale", build: "${build}" }));
    };`;
    const fresh = async () => {
      await page.evaluate(() => sessionStorage.removeItem("infrasonic.reloaded-for"));
      await page.reload();
      await page.waitForSelector(".layout");
    };
    const openAlbum = async () => {
      await page.evaluate(() => { location.hash = "#/albums/alphabeticalByName"; });
      await page.click('.grid .card .name:text("Sine Studies")');
      await page.waitForSelector("table.songs tr");
    };
    // The queue the server keeps would start the audio worker as soon as the page opens.
    const noQueue = (r) => r.abort("aborted");
    await page.route(/\/rest\/getPlayQueue/, noQueue);

    await step("a worker of another build reloads the page once", async () => {
      const worker = (r) => r.fulfill({ contentType: "text/javascript", body: stale("Init", "e2e-other") });
      await page.route("**/worker.js", worker);
      try {
        await fresh();
        const reloaded = page.waitForEvent("load", { timeout: 20000 });
        await openAlbum();
        await page.click(".actions-row button.primary");
        await reloaded;
        await page.waitForSelector(".layout");
        const noted = await page.evaluate(() => sessionStorage.getItem("infrasonic.reloaded-for"));
        if (noted !== "e2e-other") throw new Error(`noted ${noted}`);
        let again = false;
        page.once("load", () => { again = true; });
        await openAlbum();
        await page.click(".actions-row button.primary");
        await page.waitForSelector("text=/infrasonic was updated|infrasonic wurde aktualisiert/", { timeout: 20000 });
        await page.waitForTimeout(1000);
        if (again) throw new Error("reloaded a second time for the same build");
      } finally {
        await page.unroute("**/worker.js", worker);
      }
    });

    const gpu = await page.evaluate(() => !!navigator.gpu);
    if (engine === "chromium" && gpu) {
      await step("a visualizer of another build does not stop the music", async () => {
        const vis = (r) => r.fulfill({ contentType: "text/javascript", body: stale("Attach", "e2e-vis") });
        await page.route("**/visualizer.js", vis);
        try {
          await fresh();
          await openAlbum();
          await page.click(".actions-row button.primary");
          await waitPlaying(page, 1);
          let reloaded = false;
          page.once("load", () => { reloaded = true; });
          await page.keyboard.press("v");
          await page.waitForSelector(".vis-error", { timeout: 20000 });
          const text = await page.textContent(".vis-error");
          if (!/was updated|wurde aktualisiert/.test(text)) throw new Error(`the visualizer says "${text}"`);
          await waitPlaying(page, 1);
          if (reloaded) throw new Error("the page reloaded while music played");
        } finally {
          await page.unroute("**/visualizer.js", vis);
        }
      });
    }

    await page.unroute(/\/rest\/getPlayQueue/, noQueue);
    await fresh();
  }

  await step("log out forgets the server", async () => {
    await page.evaluate(() => { location.hash = "#/settings/servers"; });
    await page.click("text=Log out and forget this server");
    await page.waitForSelector("#login");
    const stored = await page.evaluate(() => localStorage.getItem("infrasonic.profiles"));
    if (stored.includes(server)) throw new Error("profile still stored");
  });
  await page.close();
}

// The player registers its service worker only away from localhost (ui/mod.rs); here the test
// registers it by hand: a reload goes through it, and an offline reload starts from its cache.
await step("service worker: a reload and a start offline", async () => {
  const page = await context.newPage();
  try {
    await page.goto(url + "#/login");
    await page.waitForSelector("#login");
    if (!await page.evaluate(() => window.isSecureContext && "serviceWorker" in navigator)) {
      return; // plain HTTP on the LAN
    }
    await page.evaluate(async () => {
      await navigator.serviceWorker.register("sw.js");
      await navigator.serviceWorker.ready;
    });
    await page.reload();
    await page.waitForSelector("#login");
    if (!await page.evaluate(() => !!navigator.serviceWorker.controller)) {
      throw new Error("the reload did not go through the service worker");
    }
    const cached = await page.evaluate(async () => {
      const [name] = await caches.keys();
      return (await (await caches.open(name)).keys()).map((r) => new URL(r.url).pathname);
    });
    for (const f of ["index.html", "pkg/infrasonic-web_bg.wasm"]) {
      if (!cached.some((p) => p.endsWith(f))) throw new Error(`${f} not cached: ${cached.join(", ")}`);
    }
    await context.setOffline(true);
    try {
      await page.reload();
      await page.waitForSelector("#login", { timeout: 20000 });
    } finally {
      await context.setOffline(false);
    }
  } finally {
    await page.evaluate(async () => {
      for (const r of await navigator.serviceWorker?.getRegistrations?.() ?? []) await r.unregister();
      for (const k of await caches.keys()) await caches.delete(k);
    }).catch(() => {});
    await page.close();
  }
});

await step("the player does not start inside another page", async () => {
  const page = await context.newPage();
  await page.setContent(`<iframe src="${url}" width="800" height="600"></iframe>`);
  const frame = await (await page.waitForSelector("iframe")).contentFrame();
  await frame.waitForFunction(() => document.body.textContent.includes("does not run inside another page"));
  if (await frame.$(".layout, #login")) throw new Error("the player started in a frame");
  await page.close();
});

await browser.close();
const relevant = errors.filter((e) => !/favicon|ERR_ABORTED/.test(e));
if (relevant.length) {
  console.log("browser errors:\n  " + relevant.slice(0, 20).join("\n  "));
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
