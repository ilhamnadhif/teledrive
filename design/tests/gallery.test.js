const test = require("node:test");
const assert = require("node:assert/strict");
const { photoBounds, zoomOffset, photoStrip } = require("../gallery");

test("Fit, actual size and quarter turns clamp pan to the image", () => {
  assert.deepEqual(photoBounds(900, 600, 1800, 1200, 0, 0.5), {
    fit: 0.5,
    dx: 0,
    dy: 0,
  });
  assert.deepEqual(photoBounds(900, 600, 1800, 1200, 0, 1), {
    fit: 0.5,
    dx: 450,
    dy: 300,
  });
  for (const a of [90, 270, -90])
    assert.deepEqual(photoBounds(900, 600, 1800, 1200, a, 1), {
      fit: 1 / 3,
      dx: 150,
      dy: 600,
    });
});
test("Zoom in then out preserves the location under the pointer", () => {
  for (const anchor of [-210, 0, 128]) {
    const offset = zoomOffset(-64, anchor, 2);
    assert.equal(zoomOffset(offset, anchor, 0.5), -64);
  }
});
test("Filmstrip stays bounded at either end of a 10,000 photo folder", () => {
  const photos = Array.from({ length: 10000 }, (_, i) => i);
  for (const index of [0, 1, 5000, 9999]) {
    const visible = photoStrip(photos, index);
    assert.equal(visible.length, 9);
    assert.ok(visible.includes(index));
  }
  assert.deepEqual(photoStrip([7], 0), [7]);
});
