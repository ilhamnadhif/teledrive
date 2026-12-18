const test = require("node:test");
const assert = require("node:assert/strict");
const { bufferedAhead, prepareVideo } = require("../gallery");

const ranges = (...pairs) => ({
  length: pairs.length,
  start: (i) => pairs[i][0],
  end: (i) => pairs[i][1],
});

test("The startup buffer counts only contiguous video at the playhead", () => {
  const buffered = ranges([0, 1], [8, 11]);
  assert.equal(bufferedAhead({ buffered, currentTime: 0.75 }), 0.25);
  assert.equal(bufferedAhead({ buffered, currentTime: 3 }), 0);
  assert.equal(bufferedAhead({ buffered, currentTime: 8 }), 3);
});

test("Video startup, pause, seek and close track the original chat", async () => {
  const calls = [];
  global.activeChat = -100;
  global.invoke = (op, p) => calls.push([op, p.chat, p.id, p.enabled]);
  global.document = {
    createElement: () => ({ setAttribute() {}, remove() {} }),
  };
  const tick = () => new Promise((done) => setImmediate(done));
  let starts = 0;
  const video = Object.assign(new EventTarget(), {
    currentTime: 0, duration: 32, readyState: 2,
    buffered: ranges([0, 0.25]), paused: true,
    after() {},
    pause() { this.paused = true; this.dispatchEvent(new Event("pause")); },
    async play() {
      starts++;
      this.paused = false;
      this.dispatchEvent(new Event("play"));
    },
  });
  const emit = (name) => video.dispatchEvent(new Event(name));
  const close = prepareVideo(video, { id: 42 });
  emit("loadeddata");
  assert.equal(starts, 0);
  video.buffered = ranges([0, 3]);
  emit("progress");
  emit("canplay");
  assert.equal(starts, 1);
  emit("playing");
  emit("seeking");
  emit("seeked");
  video.paused = true;
  emit("pause");
  emit("progress");
  assert.equal(starts, 2);
  await video.play();
  global.activeChat = -200;
  close();
  emit("progress");
  emit("play");
  await tick();
  assert.deepEqual(calls, [true, false, true, false, true, false].map(
    (enabled) => ["playback", -100, 42, enabled]
  ));
  assert.equal(starts, 3);
  video.paused = true;
  video.duration = 0.25;
  const dispose = prepareVideo(video, { id: 24 });
  emit("loadeddata");
  assert.equal(starts, 4);
  dispose();
  await tick();
  delete global.invoke;
  delete global.document;
  delete global.activeChat;
});

test("Adaptive read-ahead reacts to throughput and respects the memory budget", () => {
  const { bufferPlan } = require("../gallery");
  const fast = bufferPlan(239300000, 32, 15000000);
  const slow = bufferPlan(239300000, 32, 3000000);
  assert.ok(slow.ahead > fast.ahead && slow.start > fast.start);
  assert.equal(slow.ahead, 64);
  assert.equal(bufferPlan(100000, 60, 0).ahead, 4);
  assert.equal(bufferPlan(100000, NaN, 0).ahead, 24);
});

test("Resume positions are isolated and bounded. Video shortcuts respect bounds", () => {
  const { videoKey, videoHistory } = require("../gallery");
  const saved = new Map();
  global.localStorage = { getItem: k => saved.get(k), setItem: (k, v) => saved.set(k, v) };
  for (let i = 0; i < 160; i++) videoHistory("chat/" + i, i + 10);
  assert.equal(videoHistory("chat/0"), 0);
  assert.equal(videoHistory("chat/159"), 169);
  assert.equal(videoHistory("other/159"), 0);
  videoHistory("chat/159", 0);
  assert.equal(videoHistory("chat/159"), 0);
  delete global.localStorage;
  const player = { currentTime: 3, duration: 18, volume: 0.98, muted: true };
  const press = key => videoKey({ key, shiftKey: true, preventDefault() {} }, player);
  press("ArrowLeft");
  assert.equal(player.currentTime, 0);
  press("ArrowRight");
  assert.equal(player.currentTime, 18);
  press("ArrowUp");
  assert.equal(player.volume, 1);
  assert.equal(player.muted, false);
  press("m");
  assert.equal(player.muted, true);
});

test("A buffered seek clears the indicator without a second playing event", async () => {
  global.activeChat = -42;
  global.invoke = async () => {};
  global.document = { createElement: () => ({ setAttribute() {}, remove() {} }) };
  const media = Object.assign(new EventTarget(), {
    paused: false, readyState: 4, currentTime: 6, duration: 20,
    buffered: ranges([0, 20]), after(el) { this.indicator = el; },
    pause() { this.paused = true; this.dispatchEvent(new Event("pause")); },
    async play() { this.paused = false; this.dispatchEvent(new Event("play")); },
  });
  const close = prepareVideo(media, { id: 21, size: 20480000 });
  try {
    for (const event of ["play", "playing", "seeking", "seeked"])
      media.dispatchEvent(new Event(event));
    await new Promise(resolve => setTimeout(resolve, 350));
    assert.equal(media.indicator.hidden, true);
  } finally {
    close();
    await new Promise(resolve => setImmediate(resolve));
    delete global.activeChat;
    delete global.invoke;
    delete global.document;
  }
});

test("Wake recovery preserves progress during reload and never replays a user pause", async () => {
  const { videoHistory } = require("../gallery");
  const values = new Map();
  global.localStorage = { getItem: k => values.get(k), setItem: (k,v) => values.set(k,v) };
  global.activeChat = -123;
  global.invoke = async () => {};
  global.document = { createElement: () => ({ setAttribute() {}, remove() {} }) };
  const media = Object.assign(new EventTarget(), {
    paused: false, readyState: 1, currentTime: 9, duration: 37,
    buffered: ranges(), after() {}, loads: 0, plays: 0,
    load() {
      this.loads++;
      this.currentTime = 0;
      this.paused = true;
      this.dispatchEvent(new Event("pause"));
      this.dispatchEvent(new Event("timeupdate"));
    },
    async play() {
      this.paused = false;
      this.plays++;
      this.dispatchEvent(new Event("play"));
    },
  });
  const key = "-123/5/45/0";
  const timers = new Map();
  const timeout = global.setTimeout, clear = global.clearTimeout;
  global.setTimeout = (fn,ms) => { timers.set(ms,fn); return ms; };
  global.clearTimeout = ms => timers.delete(ms);
  const emit = name => media.dispatchEvent(new Event(name));
  const close = prepareVideo(media,{ id: 5, size: 45, added: 0 });
  try {
    localStorage.setItem("video-positions", "[null,5]");
    emit("loadedmetadata");
    emit("play");
    emit("playing");
    for (let i = 1; i <= 50; i++) {
      emit("drive-wake");
      emit("drive-wake");
      timers.get(3000)();
      assert.equal(videoHistory(key),9);
      emit("loadedmetadata");
      assert.equal(media.currentTime,9);
      assert.equal(media.plays,i);
    }
    emit("drive-wake");
    media.paused = true;
    emit("pause");
    assert.equal(timers.has(3000), false);
    emit("drive-wake");
    assert.equal(timers.has(3000),false);
    assert.equal(media.loads,50);
  } finally {
    close();
    global.setTimeout = timeout;
    global.clearTimeout = clear;
    await new Promise(resolve => setImmediate(resolve));
    delete global.localStorage;
    delete global.activeChat;
    delete global.invoke;
    delete global.document;
  }
});

test("Seeking respects pause, space during seek, rapid scrubs and closing the viewer", async () => {
  const { videoKey } = require("../gallery");
  global.activeChat = -200;
  global.document = { createElement: () => ({ setAttribute() {}, remove() {} }) };
  global.invoke = async () => {};
  const media = Object.assign(new EventTarget(), {
    paused: true, currentTime: 5, duration: 60, readyState: 4,
    after() {}, buffered: ranges([0,60]), plays: 0,
    pause() { this.paused = true; this.dispatchEvent(new Event("pause")); },
    async play() { this.plays++; this.paused = false; this.dispatchEvent(new Event("play")); },
  });
  const emit = name => media.dispatchEvent(new Event(name));
  const close = prepareVideo(media, { id: 99 });
  try {
    await media.play();
    media.pause();
    emit("seeking");
    emit("seeked");
    assert.equal(media.paused, true);
    await media.play();
    emit("seeking");
    videoKey({ key: " ", preventDefault() {} },media);
    emit("seeked");
    assert.equal(media.paused,true);
    await media.play();
    media.seeking = true;
    for (let i = 0; i < 50; i++) {
      emit("seeking");
      emit("seeked");
    }
    assert.equal(media.plays,3);
    media.seeking = false;
    emit("seeked");
    assert.equal(media.plays,4);
    emit("seeking");
  } finally {
    close();
    emit("seeked");
    await new Promise(resolve => setImmediate(resolve));
    delete global.activeChat;
    delete global.document;
    delete global.invoke;
  }
  assert.equal(media.plays,4);
});
