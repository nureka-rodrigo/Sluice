// A while that does not pass as long as somebody holds on to it. No Solid, DOM or Tauri imports, so
// Node can run the tests.

/** Calls `done` when the while is over. Once let go there is always at least `leastMs` left. */
export function createCountdown(done: () => void, leastMs: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let left = 0;
  let since = 0;
  let holds = 0;
  let running = false;
  const run = () => {
    since = Date.now();
    timer = setTimeout(() => {
      running = false;
      done();
    }, left);
  };
  const stop = () => {
    clearTimeout(timer);
    running = false;
    holds = 0;
  };
  return {
    start(ms: number): void {
      stop();
      left = ms;
      running = true;
      run();
    },
    hold(): void {
      if (holds++ > 0 || !running) return;
      clearTimeout(timer);
      left -= Date.now() - since;
    },
    release(): void {
      if (holds === 0 || --holds > 0 || !running) return;
      left = Math.max(left, leastMs);
      run();
    },
    stop,
  };
}
