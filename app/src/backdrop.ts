// Closing a dialog by a click on its backdrop. The dialogs have no padding, so an event on the
// dialog itself is one on the backdrop. The press must start there too: a text selection dragged
// out of the dialog ends with a click on it.
type Press = { target: EventTarget | null; currentTarget: EventTarget | null };

export function backdropClose(close: () => void) {
  let pressed = false;
  return {
    onPointerDown: (e: Press) => {
      pressed = e.target === e.currentTarget;
    },
    onClick: (e: Press) => {
      if (pressed && e.target === e.currentTarget) close();
    },
  };
}
