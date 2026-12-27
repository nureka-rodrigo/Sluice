import Choice from "./Choice";
import { PICTURES, type Picture } from "./look/look";
import { changeLook, shown } from "./look/lookStore";

const NAMES: Record<Picture, string> = { river: "River", chart: "Chart", bars: "Bars", map: "Map", table: "Table" };
const OPTIONS = PICTURES.map((value) => ({ value, label: NAMES[value] }));

/** How the traffic is shown. Now and History share it. */
export default function PictureChoice() {
  return <Choice name="picture" label="Picture" options={OPTIONS} value={shown().picture} onPick={(picture) => changeLook({ picture })} />;
}
