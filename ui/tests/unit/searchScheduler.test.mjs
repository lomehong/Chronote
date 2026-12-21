// P2 笔记搜索调度：防抖、单在途、取消与立即刷新。

import test from "node:test";
import assert from "node:assert/strict";
import { NoteSearchScheduler } from "../../src/notes/searchScheduler.ts";

function harness() {
  let fire = null;
  const runs = [];
  const resolvers = [];
  const scheduler = new NoteSearchScheduler(
    (query) =>
      new Promise((resolve) => {
        runs.push(query);
        resolvers.push(resolve);
      }),
    {
      delayMs: 150,
      setTimer: (callback) => {
        fire = callback;
        return 1;
      },
      clearTimer: () => {
        fire = null;
      },
    },
  );
  return { scheduler, runs, resolvers, fire: () => fire };
}

test("连续输入只保留最后一次，到期后只发一个请求", async () => {
  const h = harness();
  h.scheduler.schedule("a");
  h.scheduler.schedule("ab");
  h.scheduler.schedule("abc");
  assert.deepEqual(h.runs, []);
  h.fire()();
  assert.deepEqual(h.runs, ["abc"]);
  h.resolvers[0]();
  await Promise.resolve();
});

test("旧请求在途时新查询排队，旧请求结束后只发最新查询", async () => {
  const h = harness();
  h.scheduler.schedule("first");
  h.fire()();
  assert.deepEqual(h.runs, ["first"]);
  h.scheduler.schedule("second");
  h.scheduler.schedule("third");
  h.fire()(); // 仍在途：不启动新请求
  assert.deepEqual(h.runs, ["first"]);
  h.resolvers[0]();
  await Promise.resolve();
  await Promise.resolve();
  assert.deepEqual(h.runs, ["first", "third"]);
  h.resolvers[1]();
});

test("cancel 取消未开始的查询", () => {
  const h = harness();
  h.scheduler.schedule("will-cancel");
  h.scheduler.cancel();
  assert.equal(h.fire(), null);
  assert.deepEqual(h.runs, []);
});

test("runNow 立即执行，在途时排队", async () => {
  const h = harness();
  void h.scheduler.runNow("now");
  assert.deepEqual(h.runs, ["now"]);
  void h.scheduler.runNow("next");
  assert.deepEqual(h.runs, ["now"]);
  h.resolvers[0]();
  await Promise.resolve();
  await Promise.resolve();
  assert.deepEqual(h.runs, ["now", "next"]);
  h.resolvers[1]();
});
