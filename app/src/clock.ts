import { createSignal, onCleanup } from "solid-js";

/** The time as a signal, which moves on every `ms` as long as its owner lives. */
export function createClock(ms: number): () => Date {
  const [now, setNow] = createSignal(new Date());
  const timer = setInterval(() => setNow(new Date()), ms);
  onCleanup(() => clearInterval(timer));
  return now;
}
