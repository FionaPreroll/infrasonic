// SPDX-License-Identifier: GPL-3.0-only
// Starts the page program. A file of its own, not inline, so that the Content-Security-Policy
// allows only scripts of the player itself.
import init from './pkg/infrasonic-web.js';

if (window.top !== window.self) {
  // Another site's frame could lay its own page over the player's buttons (clickjacking). The
  // container says so with `frame-ancestors 'none'`; GitHub Pages sends no such header, and a
  // <meta> policy cannot, so the player does not start in a frame.
  document.body.textContent = 'infrasonic does not run inside another page. Open it on its own.';
} else {
  init().catch((e) => {
    document.body.textContent = 'infrasonic could not start: ' + e;
  });
}
