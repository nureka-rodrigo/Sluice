// A button with a few things to choose from. Arrow keys move among them, Esc and a click elsewhere close it.
import { createSignal, createUniqueId, For, Show } from "solid-js";
import { ChevronIcon } from "./icons";

interface Props {
  label: string;
  /** What it is of, where the label alone does not say. */
  name?: string;
  items: { label: string; onPick: () => void }[];
  disabled?: boolean;
}

export default function Menu(props: Props) {
  let button!: HTMLButtonElement;
  let menu: HTMLDivElement | undefined;
  const [open, setOpen] = createSignal(false);
  const id = createUniqueId();
  const items = () => [...(menu?.querySelectorAll("button") ?? [])];
  const show = (last = false) => {
    setOpen(true);
    items().at(last ? -1 : 0)?.focus();
  };
  const close = () => {
    button.focus();
    setOpen(false);
  };
  const key = (e: KeyboardEvent) => {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to: Record<string, number> = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 };
    if (e.key === "Escape") close();
    else if (e.key in to) all.at(to[e.key] % all.length)?.focus();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <div class="menu" onFocusOut={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOpen(false)}>
      <button
        ref={button}
        type="button"
        class="do menu__button"
        aria-label={props.name}
        aria-haspopup="menu"
        aria-expanded={open()}
        aria-controls={open() ? id : undefined}
        disabled={props.disabled}
        onClick={() => (open() ? close() : show())}
        onKeyDown={(e) => {
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          show(e.key === "ArrowUp");
        }}
      >
        {props.label}
        <ChevronIcon size={18} />
      </button>
      <Show when={open()}>
        <div class="menu__list" id={id} ref={menu} role="menu" aria-label={props.name ?? props.label} onKeyDown={key}>
          <For each={props.items}>
            {(item) => (
              <button
                type="button"
                role="menuitem"
                class="menu__one"
                tabindex={-1}
                onClick={() => {
                  close();
                  item.onPick();
                }}
              >
                {item.label}
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
