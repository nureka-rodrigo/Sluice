import type { Palette } from "./look/themes";

/** The colours of a look as a small river, with its wall, the bank and a gate that holds something back. */
export default function ThemePicture(props: { palette: Palette }) {
  const p = () => props.palette;
  return (
    <svg class="themepicture" viewBox="0 0 96 60" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <rect width="66" height="60" fill={p().water} />
      <rect x="66" width="30" height="60" fill={p().land} />
      <path d="M0 14C18 10 30 20 44 17S60 11 66 11V21C58 21 52 31 40 32S16 27 0 31Z" fill={p().down} />
      <path d="M0 35C16 31 30 37 42 36S60 38 66 38V41C58 41 50 40 40 40S14 36 0 39Z" fill={p().up} />
      <path d="M0 42C14 39 28 43 42 43S60 45 66 45V48C58 48 52 49 40 49S14 45 0 49Z" fill={p().down} />
      <path d="M66 0H68V9H66ZM66 23H68V36H66ZM66 50H68V60H66Z" fill={p().ink} />
      <rect x="63.500" y="4" width="7" height="5" rx="1" fill={p().ink} />
      <rect x="63.500" y="31" width="7" height="8" rx="1" fill={p().gate} />
      <path d="M75 15H89M75 43H86" stroke={p().ink} stroke-width="2.500" stroke-linecap="round" />
    </svg>
  );
}
