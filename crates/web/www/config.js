// Presets of this deployment. The Docker image writes this file from its environment.
// It runs before main.js refuses to start in another page's frame, so it only sets values and
// must never act on its own.
// window.INFRASONIC_CONFIG = { server: "https://music.example.org" };
window.INFRASONIC_CONFIG = window.INFRASONIC_CONFIG || {};
