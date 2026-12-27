// The map on Now: lines to the countries that something is connected to, and shades for what moved today.
import { createMemo, Show } from "solid-js";
import { calmRates, withCountry, type Calm } from "../connections";
import { followConnections, showCountry } from "../connectionsStore";
import { NO_FILTER, todayQuery } from "../historyData";
import { connected } from "../liveStore";
import type { MapAt } from "../Stage";
import { createTraffic } from "../useHistory";
import { createCountries, home } from "./countries";
import NeedsList from "./NeedsList";
import { placesNow, placesPast } from "./places";
import WorldMap from "./WorldMap";

/** What moved today adds up slowly, and the lines say what moves now. */
const TODAY_EVERY_MS = 30_000;

export default function NowMap(props: { at: MapAt }) {
  const countries = createCountries();
  const frame = followConnections();
  // One step for every second that comes, whatever else changes.
  const calm = createMemo<Calm | null>((was) => (frame() === null ? null : calmRates(was, frame()!.rows)), null);
  const known = createMemo(() => withCountry(calm()?.rows ?? [], countries.data()));
  const open = createMemo(() => {
    if (countries.data() === null || calm() === null) return null;
    const app = props.at.only();
    return placesNow(app === null ? known() : known().filter((c) => c.app === app));
  });
  const today = createTraffic(
    () =>
      connected() && countries.data() !== null
        ? {
            key: "today",
            build: (now) => {
              const { start, end, bucket_secs, utc_offset_secs } = todayQuery(now);
              return { start, end, bucket_secs, utc_offset_secs, filter: { ...NO_FILTER, scope: "internet" } };
            },
          }
        : null,
    () => TODAY_EVERY_MS,
  );
  const moved = createMemo(() => {
    const [reply, list] = [today.data(), countries.data()];
    // Without the connections it would be a map of the past.
    return reply === null || list === null || calm() === null ? null : placesPast(reply.hosts, list);
  });

  return (
    <>
      <WorldMap open={open()} moved={moved()} home={home()} time="Today" pointed={null} onPick={showCountry} pickTitle="Click to see its connections" />
      <Show when={connected() && countries.missing()}>
        <NeedsList />
      </Show>
    </>
  );
}
