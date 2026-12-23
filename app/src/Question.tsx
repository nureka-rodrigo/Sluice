import { createEffect, createUniqueId, type JSX } from "solid-js";
import { backdropClose } from "./backdrop";

interface Props {
  open: boolean;
  title: string;
  /** The button that does it. */
  yes: string;
  /** It is about a limit, so it wears the colour of the gates. */
  gate?: boolean;
  onYes: () => void;
  onClose: () => void;
  children: JSX.Element;
}

/** Asks before something that is hard to take back. */
export default function Question(props: Props) {
  const id = createUniqueId();
  let dialog!: HTMLDialogElement;
  createEffect(() => {
    if (props.open && !dialog.open) dialog.showModal();
    if (!props.open && dialog.open) dialog.close();
  });
  return (
    <dialog class="question" ref={dialog} aria-labelledby={id} onClose={() => props.onClose()} {...backdropClose(() => props.onClose())}>
      <div class="question__body">
        <h2 class="question__title" id={id}>{props.title}</h2>
        {props.children}
        <div class="question__acts">
          {/* Focused first, so that a second Enter does nothing. */}
          <button type="button" class="do" autofocus onClick={() => props.onClose()}>
            Cancel
          </button>
          <button
            type="button"
            class="do"
            classList={{ "do--gate": props.gate, "do--main": !props.gate }}
            onClick={() => {
              // Closed first, so that it is out of the way of the admin prompt.
              props.onClose();
              props.onYes();
            }}
          >
            {props.yes}
          </button>
        </div>
      </div>
    </dialog>
  );
}
