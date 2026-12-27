// 404 (§17.2): page not found, with a search box.
import { EmptyState, Input } from "@swanomaly/ui/components";

export default function NotFound() {
  return (
    <div className="ex-main ex-center">
      <h1 className="sr-only">Page not found</h1>
      <EmptyState
        title="Page not found"
        icon="search"
        headingLevel={2}
        actions={
          <form action="/search" role="search" className="ex-searchform ex-searchform--center">
            <Input name="q" label="Search" hideLabel placeholder="Height, hash, address or table code" startIcon="search" size="lg" autoComplete="off" spellCheck={false} className="ex-searchform__input" />
            <button type="submit" className="swn-btn" data-variant="primary" data-size="lg">
              <span className="swn-btn__label">Search</span>
            </button>
          </form>
        }
      >
        No block, transaction, address or table matches this page. A payment appears here only once a block includes it. Search for a height, a hash, an address or a table code.
      </EmptyState>
    </div>
  );
}
