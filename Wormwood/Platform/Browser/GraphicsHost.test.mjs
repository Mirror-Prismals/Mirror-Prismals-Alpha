import test from 'node:test';
import assert from 'node:assert/strict';
import { interleaveTriangles, viewportSnapshot } from './GraphicsHost.mjs';

test('viewport query keeps CSS and backing dimensions distinct without drawing or consuming input', () => {
  const canvas=Object.freeze({width:1920,height:1200,clientWidth:960,clientHeight:600});
  assert.deepEqual(viewportSnapshot(canvas),{
    width:1920,height:1200,logical_width:960,logical_height:600,
    keys:[false,false,false],drawn:false,closed:false,
  });
});
test('existing packed triangle positions and attributes become shader vertices', () => {
  const packet = Float32Array.from({ length: 48 }, (_, i) => i);
  const result = interleaveTriangles(packet);
  assert.deepEqual(Array.from(result.slice(0, 24)), [0,1,2,3,12,13,14,15,4,5,6,7,16,17,18,19,8,9,10,11,20,21,22,23]);
  assert.equal(result[24], 24);
  assert.equal(packet[4], 4);
});
test('malformed and nonfinite geometry never reaches the GPU', () => {
  assert.throws(() => interleaveTriangles(new Float32Array(23)));
  const packet = new Float32Array(24); packet[20] = Infinity;
  assert.throws(() => interleaveTriangles(packet));
  assert.throws(() => interleaveTriangles(new Float32Array(262145 * 24)));
  assert.equal(interleaveTriangles(new Float32Array()).length, 0);
});
