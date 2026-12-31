// Run with `gjs -m tests/extension-geometry.js` (or `node`).
import {bubblePosition, restoreFrame, savedPosition} from '../extension/geometry.js';

function assertEqual(actual, expected, message) {
    const [a, e] = [JSON.stringify(actual), JSON.stringify(expected)];
    if (a !== e)
        throw new Error(`${message}: expected ${e}, got ${a}`);
}

// A top panel and a left dock. The sizes give whole pixels for quarter positions.
const monitor = {x: 1920, y: 0, width: 1920, height: 1080};
const workArea = {x: 1984, y: 32, width: 1856, height: 1048};

for (const x of [0, 0.25, 0.5, 1]) {
    for (const y of [0, 0.25, 0.5, 1]) {
        const frame = restoreFrame({x, y, width: 240}, workArea);
        assertEqual(savedPosition(frame, workArea), {x, y}, 'round trip');
    }
}

assertEqual(bubblePosition({x: 2340, y: 420, width: 240, height: 240}, monitor),
    {x: 0.25, y: 0.5, width: 0.125}, 'the app gets monitor-relative values');
