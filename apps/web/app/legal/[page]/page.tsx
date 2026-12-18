// Legal pages (§17.2): the text lives in lib/legal-content.tsx. An unknown page is a real 404 (dynamicParams is off).
import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";

import { LEGAL_PAGES, legalPage } from "@/lib/legal-content";

export const dynamicParams = false;
export const dynamic = "force-dynamic";

export function generateStaticParams() {
  return LEGAL_PAGES.map((p) => ({ page: p.slug }));
}

export async function generateMetadata({ params }: { params: Promise<{ page: string }> }): Promise<Metadata> {
  const p = legalPage((await params).page);
  return p ? { title: p.title, description: p.summary } : {};
}

export default async function Legal({ params }: { params: Promise<{ page: string }> }) {
  const p = legalPage((await params).page);
  if (!p) notFound();
  return (
    <article className="prose-page">
      <nav aria-label="Breadcrumb" className="text-12 text-text-secondary">
        <Link href="/legal" className="underline">
          Legal
        </Link>
      </nav>
      <h1>{p.title}</h1>
      <p className="meta">Last updated {p.updated}. English is the only language of these texts.</p>
      {p.body()}
    </article>
  );
}
