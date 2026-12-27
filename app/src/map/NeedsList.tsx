import { BedNote } from "../Bed";
import { countryList } from "../listsStore";

/** Says what the map is missing, and gets it when asked to. */
export default function NeedsList() {
  const state = countryList.state;
  const text = () => {
    if (state().busy) return "The country list is on its way.";
    return state().error ?? "To know which country an address is in, the map needs the country list. It is about 11 MB from GitHub, and Sluice reads it on this PC.";
  };
  return (
    <BedNote text={text()}>
      <button type="button" class="do" disabled={state().busy} onClick={() => void countryList.download()}>
        {state().busy ? "Downloading" : "Download"}
      </button>
    </BedNote>
  );
}
