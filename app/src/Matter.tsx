// A part of the Settings screen: its name in the margin, and what belongs to it beside it.
import { createUniqueId, type JSX } from "solid-js";
import { query } from "./place";
import { inPart, matchesSetting, type SettingId, type SettingPart } from "./settingList";

/** Whether a setting is on show, given what is looked for. */
export const shows = (id: SettingId) => matchesSetting(id, query());

/** `setting` is given when the part is one setting, or can be gone to as a whole. */
export default function Matter(props: { title: SettingPart; setting?: SettingId; children: JSX.Element }) {
  const id = createUniqueId();
  return (
    <section class="matter" aria-labelledby={id} data-setting={props.setting} hidden={!inPart(props.title).some(shows)}>
      <h2 class="matter__title" id={id}>{props.title}</h2>
      <div class="matter__body">{props.children}</div>
    </section>
  );
}

/** One of several settings in a part. */
export function One(props: { setting: SettingId; children: JSX.Element }) {
  return (
    <div class="matter__one" data-setting={props.setting} hidden={!shows(props.setting)}>
      {props.children}
    </div>
  );
}

/** Something to read, with what can be done about it beside it. */
export function Item(props: { name: string; note?: JSX.Element; trouble?: string | null; children?: JSX.Element }) {
  return (
    <div class="item">
      <div class="item__words">
        <p class="item__name">{props.name}</p>
        <div class="note">{props.note}</div>
        <p class="item__trouble" role="status">{props.trouble}</p>
      </div>
      <div class="item__acts">{props.children}</div>
    </div>
  );
}
