import { test } from "node:test";
import assert from "node:assert/strict";
import { equalEarth, MAP } from "./project.ts";

test("the map is as wide as the world and goes from the ice in the north to Cape Horn", () => {
  assert.deepEqual(equalEarth(-180, 0).map(Math.round)[0], 0);
  assert.deepEqual(equalEarth(180, 0).map(Math.round)[0], MAP.width);
  assert.equal(equalEarth(0, 0)[0], MAP.width / 2);
  for (const [lon, lat] of [[-67, -55.9], [-30, 83.6], [147, -43], [25, 71]]) {
    const [x, y] = equalEarth(lon, lat);
    assert.ok(x > 0 && x < MAP.width && y > 0 && y < MAP.height, `${lon}, ${lat}`);
  }
});

test("areas keep their size, wherever they are", () => {
  // Ten degrees each way, at the equator and far north, against their size on a globe.
  const area = (lat: number) => {
    const steps = 200;
    let sum = 0;
    for (let i = 0; i < steps; i++) {
      const [a, b] = [lat + (i * 10) / steps, lat + ((i + 1) * 10) / steps];
      const wide = (at: number) => equalEarth(10, at)[0] - equalEarth(0, at)[0];
      sum += ((wide(a) + wide(b)) / 2) * (equalEarth(0, a)[1] - equalEarth(0, b)[1]);
    }
    const sin = (at: number) => Math.sin((at * Math.PI) / 180);
    return sum / (sin(lat + 10) - sin(lat));
  };
  assert.ok(Math.abs(area(60) / area(0) - 1) < 0.001, `${area(60) / area(0)}`);
});
