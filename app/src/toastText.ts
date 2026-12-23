// Pure parts of the toast (snackbar): how long it stays and what it says.
// No Solid imports, so Node's type stripping can run the tests.

export type ToastTone = "info" | "error";

/** How long a toast stays, in milliseconds. A failure stays longer, as it needs reading, and so does one with a button. */
export function toastDuration(tone: ToastTone, button = false): number {
  return tone === "error" || button ? 8_000 : 5_000;
}

/** What an export tells the user: where the file went, or why it did not. */
export function exportToast(outcome: { where: string } | { error: unknown }): { message: string; tone: ToastTone } {
  if ("where" in outcome) return { message: `Exported to ${outcome.where}`, tone: "info" };
  const why = typeof outcome.error === "string" && outcome.error !== "" ? outcome.error : "unknown error";
  return { message: `Could not export: ${why}`, tone: "error" };
}
