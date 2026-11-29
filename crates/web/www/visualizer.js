// SPDX-License-Identifier: GPL-3.0-only
// The visualizer worker: MilkDrop presets rendered with WebGPU into a canvas the page hands
// over. Messages that arrive while the module loads are kept and handed over once it runs.
import init from './pkg/infrasonic-visualizer-worker.js';

const early = [];
self.onmessage = (e) => early.push(e);
await init();
for (const e of early) {
  self.onmessage(e);
}
