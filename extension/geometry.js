// Pure conversions, without gi:// imports so that they run outside GNOME Shell.
// Rectangles are {x, y, width, height} in stage pixels.

const clamp = value => Math.max(0, Math.min(1, value));

const relative = (frame, area) => ({
    x: clamp((frame.x - area.x) / Math.max(1, area.width - frame.width)),
    y: clamp((frame.y - area.y) / Math.max(1, area.height - frame.height)),
});

// The bubble frame for a saved position and width.
export function restoreFrame(saved, workArea) {
    const size = Math.min(saved.width, workArea.width, workArea.height);
    return {
        x: workArea.x + Math.round(saved.x * (workArea.width - size)),
        y: workArea.y + Math.round(saved.y * (workArea.height - size)),
        width: size,
        height: size,
    };
}

// The position to store: relative to the work area, as restoreFrame() reads it.
export function savedPosition(frame, workArea) {
    return relative(frame, workArea);
}

// The app composites the bubble on the whole monitor, not on the work area.
export function bubblePosition(frame, monitor) {
    return {...relative(frame, monitor), width: frame.width / monitor.width};
}
