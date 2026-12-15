"use strict";
const $ = (id) => document.getElementById(id);
const root = document.documentElement;
// Background, panel, foreground, secondary ink, accent, highlight, swatch.
const themes = {
  Ember: ["100b09", "1c110d", "fff1e5", "c8afa1", "ff6b31", "ffbd6c", "ff581b"],
  Molten: [
    "150e03",
    "271907",
    "fff5e0",
    "dfc3a1",
    "ff9326",
    "ffca65",
    "ffa01b",
  ],
  Crimson: [
    "120708",
    "260c0d",
    "ffeddf",
    "d7aaa5",
    "ff5345",
    "ff9d7a",
    "ed2928",
  ],
  Tide: ["040d1b", "09182d", "e5f3ff", "a4c3df", "4da9ff", "b0eeff", "4da9ff"],
  Orchid: [
    "10091c",
    "190f29",
    "f4eaff",
    "cbb2e7",
    "b489ff",
    "fac6ff",
    "b489ff",
  ],
  Jade: ["031512", "081f1c", "e2fff3", "a1d5c1", "40e2a3", "d4faa3", "40e2a3"],
  Sakura: [
    "1a0a14",
    "28101e",
    "ffeaf4",
    "e8b2cb",
    "ff76ae",
    "ffd3a8",
    "ff76ae",
  ],
  Paper: ["fff9ed", "f8efd9", "32231a", "634937", "a53b13", "773114", "f1d4a5"],
  Frost: ["f6fbff", "eaf3fb", "132545", "354e73", "1756b9", "193d79", "c0dfff"],
};
const swatches = $("swatches");
let current = "Ember";
function selectTheme(name) {
  current = name;
  const slug = name.toLowerCase();
  const colors = themes[name];
  root.dataset.theme = slug;
  root.style.colorScheme = ["Paper", "Frost"].includes(name) ? "light" : "dark";
  ["bg", "panel", "ink", "dim", "hot", "shine"].forEach((token, i) =>
    root.style.setProperty("--" + token, "#" + colors[i]),
  );
  document.querySelector('meta[name="theme-color"]').content = "#" + colors[0];
  $("selection").textContent = name;
  for (const button of swatches.children)
    button.setAttribute("aria-pressed", button.title === name);
  $("screen").src = `media/${slug}.webp`;
  $("screen").alt =
    `Ruby Notes editing an astronomy journal in the ${name} theme`;
  $("expand").href = $("screen").src;
  drawLandscape();
}
for (const [name, colors] of Object.entries(themes)) {
  const button = document.createElement("button");
  button.type = "button";
  button.title = name;
  button.setAttribute("aria-label", name);
  button.setAttribute("aria-pressed", name === current);
  button.style.setProperty("--swatch", "#" + colors[6]);
  button.addEventListener("click", () => selectTheme(name));
  swatches.append(button);
}
// Render a low-resolution, ordered-dither ridgeline at either side of the title.
// Only redraw when its dimensions or the selected palette change.
const sky = $("sky");
function drawLandscape() {
  const c = sky.getContext("2d");
  if (!c) return;
  const w = (sky.width = Math.ceil(sky.clientWidth / 4));
  const h = (sky.height = Math.ceil(sky.clientHeight / 4));
  const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  const colors = themes[current];
  for (let x = 0; x < w; x++) {
    const u = x / w;
    const edge = Math.abs(u * 2 - 1);
    const strength = Math.max(0, (edge - 0.38) / 0.62);
    const ridge =
      0.97 -
      0.52 * strength +
      0.06 * Math.sin(27 * u) +
      0.04 * Math.cos(44 * u) +
      0.014 * Math.sin(166 * u);
    for (let y = 0; y < h; y++) {
      const v = y / h;
      const t = (bayer[(x % 4) + 4 * (y % 4)] + 0.5) / 16;
      const star = (x * 401 + y * 173 + x * y * 37) % 601 === 2;
      const height = v - ridge;
      const glow = strength * Math.exp(-Math.abs(height) * 5);
      if (star && height < 0 && edge > 0.54) {
        c.globalAlpha = 0.75;
        c.fillStyle = "#" + colors[5];
      } else if (height < 0 && t < glow) {
        c.globalAlpha = 0.55 * strength;
        c.fillStyle = "#" + colors[4];
      } else if (height >= 0 && t < 0.28 + 0.3 * Math.cos(x / 7 - y / 5)) {
        c.globalAlpha = strength * 0.18;
        c.fillStyle = "#" + colors[4];
      } else continue;
      c.fillRect(x, y, 1, 1);
    }
  }
}
new ResizeObserver(drawLandscape).observe(sky);
function updateSample() {
  $("sample").style.fontFamily = `"${$("face").value}", monospace`;
  $("sample").style.fontSize = $("size").value + "px";
  $("size-label").value = $("size").value + " px";
}
$("face").addEventListener("change", updateSample);
$("size").addEventListener("input", updateSample);
$("reset").addEventListener("click", () => {
  $("face").selectedIndex = 0;
  $("size").value = $("size").defaultValue;
  $("sample").value = $("sample").defaultValue;
  updateSample();
});
const descriptions = {
  reading: "A field journal in Reading view",
  graph: "A graph of linked notes in Orchid",
  canvas: "A board with connected Markdown cards in Tide",
  appearance: "The font menu and nine theme swatches in Appearance settings",
};
const views = document.querySelectorAll("[data-view]");
for (const item of views)
  item.addEventListener("click", () => {
    for (const button of views)
      button.setAttribute("aria-pressed", button === item);
    $("view").src = `media/${item.dataset.view}.webp`;
    $("view").alt = descriptions[item.dataset.view];
    $("view-link").href = $("view").src;
  });
$("copy").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText($("cmd").textContent);
    $("copy").textContent = "Copied!";
  } catch {
    const range = document.createRange();
    range.selectNodeContents($("cmd"));
    window.getSelection().removeAllRanges();
    window.getSelection().addRange(range);
    $("copy").textContent = "Selected";
  }
  setTimeout(() => {
    $("copy").textContent = "Copy";
  }, 2200);
});
