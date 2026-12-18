// Lifecycle of the connection stream, apart from Tauri and Solid so Node's
// type stripping can test it. The stream runs only while the Connections
// view is mounted and the window is shown.
import type { ConnectionsFrame } from "./types";

export interface StreamIo {
  /** Subscribe to frames; resolves to the unlisten function. */
  listen: (onFrame: (frame: ConnectionsFrame) => void) => Promise<() => void>;
  /** Ask the app to start sending frames. */
  start: () => Promise<unknown>;
  /** Ask the app to stop sending frames. */
  stop: () => Promise<unknown>;
  /** Whether the window is hidden. */
  hidden: () => boolean;
}

export interface ConnectionStream {
  /** The view appeared. */
  mount: () => void;
  /** The window was hidden or shown. */
  visibilityChanged: () => void;
  /** The view went away. */
  unmount: () => void;
}

export function connectionStream(io: StreamIo, onFrame: (frame: ConnectionsFrame) => void): ConnectionStream {
  let mounted = false;
  let running = false;
  // Changes on every run and halt, so a run still waiting on `listen` can tell it was cancelled.
  let epoch = 0;
  let unlisten: (() => void) | undefined;

  const run = () => {
    if (!mounted || running || io.hidden()) return;
    running = true;
    const mine = ++epoch;
    // Listen before asking: the daemon sends a frame as soon as we subscribe.
    io.listen((frame) => {
      // One late event can still arrive after stop.
      if (running && mine === epoch) onFrame(frame);
    }).then(
      (un) => {
        if (mine !== epoch) return un();
        unlisten = un;
        io.start().catch(() => {});
      },
      () => {
        if (mine === epoch) running = false;
      },
    );
  };

  const halt = () => {
    if (!running) return;
    running = false;
    epoch += 1;
    unlisten?.();
    unlisten = undefined;
    io.stop().catch(() => {});
  };

  return {
    mount() {
      mounted = true;
      run();
    },
    visibilityChanged() {
      if (io.hidden()) halt();
      else run();
    },
    unmount() {
      mounted = false;
      halt();
    },
  };
}
