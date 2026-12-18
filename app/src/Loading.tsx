/**
 * The app's one loading indicator: an M3 indeterminate circular progress. It
 * stands in for any text like "Loading…" while something is being read. The
 * label is for screen readers and is not drawn.
 */
export default function Loading(props: { label: string; size?: number }) {
  const size = () => props.size ?? 40;
  return (
    <span class="loading" role="status">
      <svg class="spinner" width={size()} height={size()} viewBox="0 0 48 48" aria-hidden="true">
        <circle cx="24" cy="24" r="20" />
      </svg>
      <span class="visually-hidden">{props.label}</span>
    </span>
  );
}
