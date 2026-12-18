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
  video.paused = true;
  emit("pause");
  emit("progress");
  assert.equal(starts, 1);
  await video.play();
  global.activeChat = -200;
  close();
  emit("progress");
  emit("play");
  await tick();
  assert.deepEqual(calls, [true, false, true, false, true, false].map(
    (enabled) => ["playback", -100, 42, enabled]
  ));
  assert.equal(starts, 2);
  video.paused = true;
  video.duration = 0.25;
  const dispose = prepareVideo(video, { id: 24 });
  emit("loadeddata");
  assert.equal(starts, 3);
  dispose();
  await tick();
  delete global.invoke;
  delete global.document;
  delete global.activeChat;
});
