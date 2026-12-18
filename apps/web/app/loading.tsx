// Loading state (§17.1): ink-spread skeletons laid out like a page (a title band, then cards), so nothing jumps when the page arrives.
export default function Loading() {
  return (
    <div role="status" aria-busy="true" aria-label="Loading" className="skeleton-pg">
      <div className="phero">
        <div className="wrap phero-inner">
          <div className="skeleton sk-eyebrow" />
          <div className="skeleton sk-title" />
          <div className="skeleton sk-lead" />
        </div>
      </div>
      <div className="wrap sk-grid">
        {Array.from({ length: 6 }, (_, i) => (
          <div key={i} className="skeleton sk-card" />
        ))}
      </div>
    </div>
  );
}
