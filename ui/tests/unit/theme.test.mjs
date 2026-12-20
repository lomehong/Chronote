// 主题三选（ui-design v0.3 §8）：system / light / dark → 生效主题。

import test from "node:test";
import assert from "node:assert/strict";
import { resolveTheme } from "../../src/shared/theme.ts";

test("resolveTheme：三选与系统模式", () => {
  assert.equal(resolveTheme("system", true), "light");
  assert.equal(resolveTheme("system", false), "dark");
  assert.equal(resolveTheme("light", false), "light");
  assert.equal(resolveTheme("dark", true), "dark");
});
