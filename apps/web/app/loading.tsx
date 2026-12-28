// Loading state (§17.1): the shape of a page, a dark band with the place of the title, then lines, so nothing jumps when the page arrives.
export default function Loading() {
  return (
    <div role="status" aria-busy="true" aria-label="Loading">
      <div className="stage is-short" data-theme="ink">
        <div className="stage__in w-wait">
          <div className="skeleton" />
          <div className="skeleton" />
        </div>
      </div>
      <div className="v-sec w-wait">
        {Array.from({ length: 4 }, (_, i) => (
          <div key={i} className="skeleton" />
        ))}
      </div>
    </div>
  );
}
