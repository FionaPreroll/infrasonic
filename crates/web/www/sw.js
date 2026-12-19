// SPDX-License-Identifier: GPL-3.0-only
// Keeps the player itself available offline and quick to start. Requests to music servers
// are never touched. The build replaces the version, so a new release replaces the cache.
const CACHE = 'infrasonic-__VERSION__';
const SHELL = [
  './',
  'index.html',
  'tokens.css',
  'style.css',
  'config.js',
  'main.js',
  'worker.js',
  'audio-worklet.js',
  'manifest.webmanifest',
  'icon.svg',
  'pkg/infrasonic-web.js',
  'pkg/infrasonic-web_bg.wasm',
];
// The audio worker is cached when it first loads (on the first song), the visualizer when it
// first shows, not at install, so that the first visit stays small. The full preset collection
// is never cached here: the visualizer keeps it in the browser's storage if the user asks.

self.addEventListener('install', (e) => {
  // Past the browser's HTTP cache, as below: a copy from before the deployment must not be kept
  // under this deployment's name.
  const fresh = SHELL.map((u) => new Request(u, { cache: 'no-cache' }));
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(fresh)).then(() => self.skipWaiting()));
});

self.addEventListener('activate', (e) => {
  e.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

// The player's own files, by their path in its scope: only these are answered from here. Anything
// else under the same scope (a music server behind the same proxy, such as `/navidrome/`, its
// pages and its API) goes to the network untouched and is never cached.
const OWN = new Set([
  ...SHELL.map((p) => p.replace(/^\.\/$/, '')),
  'visualizer.js',
  'icon-192.png',
  'icon-512.png',
  'visualizer/starter.zip',
  'visualizer/lactea-presets.json',
]);
const SCOPE = new URL('./', self.location).pathname;

function own(url) {
  if (url.origin !== self.location.origin || url.search || !url.pathname.startsWith(SCOPE)) {
    return false;
  }
  const path = url.pathname.slice(SCOPE.length);
  // wasm-bindgen's output, also its `snippets/` folder should a dependency ever bring one.
  return OWN.has(path) || /^pkg\/([\w.-]+\/)*[\w.-]+\.(js|wasm)$/.test(path);
}

self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== 'GET' || !own(url)) {
    return;
  }
  // The network first, so that deployments show up; the cache when offline. `no-cache` asks the
  // server even where the browser's HTTP cache still holds a copy (GitHub Pages allows ten
  // minutes): otherwise a page and the workers it loads later could come from different
  // deployments, and the reload that fixes this (crates/web/src/ui/stale.rs) would bring the old
  // page again.
  e.respondWith(
    fetch(e.request, { cache: 'no-cache' })
      .then((r) => {
        if (r.ok) {
          const copy = r.clone();
          caches.open(CACHE).then((c) => c.put(e.request, copy));
        }
        return r;
      })
      .catch(() => caches.match(e.request).then((r) => r || caches.match('index.html'))),
  );
});
