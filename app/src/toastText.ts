// Pure parts of the toast (snackbar): how long it stays and what it says.
// No Solid imports, so Node's type stripping can run the tests.

export type ToastTone = "info" | "error";

/** How long a toast stays, in milliseconds. A failure stays longer: it needs reading. */
export function toastDuration(tone: ToastTone): number {
  return tone === "error" ? 8_000 : 5_000;
}

/** What an export tells the user: where the file went, or why it did not. */
export function exportToast(outcome: { where: string } | { error: unknown }): { message: string; tone: ToastTone } {
  if ("where" in outcome) return { message: `Exported to ${outcome.where}`, tone: "info" };
  const why = typeof outcome.error === "string" && outcome.error !== "" ? outcome.error : "unknown error";
  return { message: `Could not export: ${why}`, tone: "error" };
}
