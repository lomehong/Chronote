import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { join } from "node:path";

const DIR = join(import.meta.dirname, "..", "..", "src", "styles");
const files = fs.readdirSync(DIR).filter((file) => file.endsWith(".css"));
const sources = files.map((file) => ({ file, text: fs.readFileSync(join(DIR, file), "utf8") }));

test("全部 CSS var() 引用都有定义", () => {
  const defined = new Set();
  for (const { text } of sources) {
    for (const match of text.matchAll(/--([\w-]+)\s*:/g)) defined.add(match[1]);
  }
  const missing = [];
  for (const { file, text } of sources) {
    for (const match of text.matchAll(/var\(--([\w-]+)/g)) {
      if (!defined.has(match[1])) missing.push(`${file}: --${match[1]}`);
    }
  }
  assert.deepEqual([...new Set(missing)], []);
});

function rgb(hex) {
  return hex.match(/[0-9a-f]{2}/gi).map((part) => parseInt(part, 16) / 255);
}
function luminance(color) {
  return color
    .map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4))
    .reduce((sum, value, index) => sum + value * [0.2126, 0.7152, 0.0722][index], 0);
}
function ratio(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
function mix(fg, bg, alpha) {
  return fg.map((value, index) => value * alpha + bg[index] * (1 - alpha));
}
function themeValues(block, names) {
  return Object.fromEntries(names.map((name) => {
    const match = block.match(new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`));
    assert.ok(match, `缺少令牌 --${name}`);
    return [name, rgb(match[1])];
  }));
}

const tokenText = sources.find(({ file }) => file === "tokens.css").text;
const lightMarker = ':root[data-theme="light"] {';
const darkBlock = tokenText.slice(0, tokenText.indexOf(lightMarker));
const lightBlock = tokenText.slice(tokenText.indexOf(lightMarker));
const names = ["card", "accent-text", "red-text", "orange", "orange-text", "green", "green-text", "red", "blue"];

for (const [theme, block] of [["dark", darkBlock], ["light", lightBlock]]) {
  test(`${theme}：状态标签与文字按钮达到 4.5:1`, () => {
    const colors = themeValues(block, names);
    for (const [kind, base, ink] of [
      ["amber", "orange", "orange-text"],
      ["green", "green", "green-text"],
      ["red", "red", "red-text"],
      ["blue", "blue", "accent-text"],
    ]) {
      const surface = mix(colors[base], colors.card, 0.18);
      assert.ok(ratio(colors[ink], surface) >= 4.5, `${theme} ${kind}: ${ratio(colors[ink], surface).toFixed(2)}:1`);
    }
    assert.ok(ratio(colors["accent-text"], colors.card) >= 4.5, `${theme} accent text`);
    assert.ok(ratio(colors["red-text"], colors.card) >= 4.5, `${theme} red text`);
  });
}
