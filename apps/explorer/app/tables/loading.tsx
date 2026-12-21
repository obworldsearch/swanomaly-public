// The skeleton of the tables page: the heading, then a grid of cards of the same size as the real ones.
export default function Loading() {
  return (
    <div className="ex-main ai-main" role="status" aria-busy="true">
      <span className="sr-only">Loading the tables</span>
      <div className="ai-pagehead" aria-hidden="true">
        <span className="sk sk-line w-s" />
        <span className="sk sk-fig" />
        <span className="sk sk-line w-xl" />
      </div>
      <ul className="ai-tables" role="list" aria-hidden="true">
        {Array.from({ length: 6 }, (_, i) => (
          <li key={i}>
            <span className="sk ai-sk-tile" />
          </li>
        ))}
      </ul>
    </div>
  );
}
