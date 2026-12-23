// What the wall is for, on the bank as long as no app has a place there: a gate in each of its positions.
import { For } from "solid-js";

interface Position {
  name: string;
  means: string;
  /** How far its plate is down. */
  depth: number;
  /** Uploads above and downloads below, on their way to the gate. */
  up: string;
  down: string;
}

const POSITIONS: Position[] = [
  {
    name: "Open",
    means: "The app uses the network as it likes.",
    depth: 0,
    up: "M0 6C34 -1 70 7 120 0V13C76 20 36 12 0 18Z",
    down: "M0 20C36 14 76 22 120 15V40C80 45 38 36 0 42Z",
  },
  {
    name: "Lowered",
    means: "Its uploads go no faster than you allow.",
    depth: 0.42,
    up: "M0 4C34 -3 74 6 120 17V21C78 18 36 12 0 18Z",
    down: "M0 20C36 14 78 20 120 23V40C80 45 38 36 0 42Z",
  },
  {
    name: "Shut",
    means: "The app is blocked.",
    depth: 1,
    up: "M0 6C34 -1 70 7 120 0V13C76 20 36 12 0 18Z",
    down: "M0 20C36 14 76 22 120 15V40C80 45 38 36 0 42Z",
  },
];

export default function Primer() {
  return (
    <section class="primer onland" aria-labelledby="primer">
      <h2 class="primer__title" id="primer">Every app gets a gate in this wall</h2>
      <ul class="primer__list">
        <For each={POSITIONS}>
          {(p) => (
            <li class="primer__one">
              <svg class="primer__flow" viewBox="0 0 120 40" preserveAspectRatio="none" aria-hidden="true">
                <path d={p.up} fill="var(--up)" />
                <path d={p.down} fill="var(--down)" />
              </svg>
              <span class="gate" classList={{ "gate--held": p.depth > 0 }} aria-hidden="true">
                <span class="gate__opening" />
                <span class="gate__plate" style={{ "--depth": p.depth }} />
              </span>
              <p class="primer__words">
                <strong>{p.name}</strong>
                {p.means}
              </p>
            </li>
          )}
        </For>
      </ul>
      <p class="note">Click a gate to shut it, or drag it part of the way down.</p>
    </section>
  );
}
