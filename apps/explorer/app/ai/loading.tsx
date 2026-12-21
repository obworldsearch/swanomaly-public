// The skeleton of the AI page: the same boxes as the hero, the four figures and the first row of cards, so nothing moves when the data arrives.
export default function Loading() {
  return (
    <div className="ex-main ai-main" role="status" aria-busy="true">
      <span className="sr-only">Loading the AI models</span>
      <div className="ai-hero" aria-hidden="true">
        <div className="ai-hero__copy">
          <span className="sk sk-line w-s" />
          <span className="sk sk-fig" />
          <span className="sk sk-line w-xl" />
          <span className="sk sk-line w-l" />
        </div>
        <div className="ai-hero__stage">
          <span className="sk ai-sk-ring" />
        </div>
      </div>
      <div className="ai-figures" aria-hidden="true">
        {Array.from({ length: 4 }, (_, i) => (
          <span key={i} className="sk ai-sk-fig" />
        ))}
      </div>
      <ul className="ai-cards" role="list" aria-hidden="true">
        {Array.from({ length: 3 }, (_, i) => (
          <li key={i}>
            <span className="sk ai-sk-card" />
          </li>
        ))}
      </ul>
    </div>
  );
}
