// Unknown address. Next's built-in page carries inline styles, which the content security policy refuses.
import Link from "next/link";

export default function NotFound() {
  return (
    <div className="w-card w-center">
      <h1 className="t-headline">Page not found</h1>
      <p>This wallet has a single page.</p>
      <p>
        <Link href="/">Open the wallet</Link>
      </p>
    </div>
  );
}
