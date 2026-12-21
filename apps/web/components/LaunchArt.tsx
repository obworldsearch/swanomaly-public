// Drawings for the wallet and download pages: a wallet card whose address is made of two keys, a download that is checked before it runs, and the
// three kinds of device. Line art in the site's tokens, decorative (each carries a text alternative or sits beside the words it shows).
import { MAINNET } from "@/lib/site";

export function WalletArt() {
  return (
    <svg viewBox="0 0 520 380" role="img" aria-label={`A wallet card showing an address that starts with ${MAINNET.addressPrefix}, made from two keys, ${MAINNET.signatures}, both checked before a payment.`} focusable="false">
      <rect className="wc-card" x="74" y="38" width="410" height="248" rx="18" opacity="0.45" />
      <rect className="wc-card" x="40" y="70" width="440" height="250" rx="18" />
      <text className="wc-s" x="68" y="110">
        Swanomaly wallet
      </text>
      <text className="wc-t" x="68" y="150">
        Your address
      </text>
      <text className="wc-m" x="68" y="182">
        {MAINNET.addressPrefix}q&#8230;
      </text>
      <line className="wc-line" x1="68" y1="206" x2="452" y2="206" />
      <circle className="wc-key-a" cx="118" cy="256" r="28" />
      <circle className="wc-key-b" cx="162" cy="256" r="28" />
      <path className="wc-join" d="M190 256 H300" />
      <text className="wc-s" x="106" y="300" textAnchor="middle">
        Ed25519
      </text>
      <text className="wc-s" x="174" y="300" textAnchor="middle">
        ML-DSA-65
      </text>
      <rect className="wc-card" x="300" y="232" width="152" height="48" rx="10" />
      <text className="wc-s" x="340" y="262">
        Both agree
      </text>
      <path className="wc-ok" d="M316 256 l7 8 l14 -16" />
    </svg>
  );
}

export function DownloadArt() {
  return (
    <svg viewBox="0 0 520 380" role="img" aria-label="A file with its checksum and signature, checked before it runs." focusable="false">
      <rect className="wc-card" x="60" y="60" width="260" height="250" rx="16" />
      <path className="wc-line" d="M92 112 H288 M92 142 H250 M92 172 H270" />
      <text className="wc-s" x="92" y="98">
        swanomaly-miner
      </text>
      <rect className="wc-card" x="206" y="214" width="250" height="96" rx="12" />
      <text className="wc-s" x="226" y="244">
        SHA-256
      </text>
      <text className="wc-m" x="226" y="268">
        &#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;&#8226;
      </text>
      <text className="wc-s" x="226" y="294">
        minisign signature
      </text>
      <circle className="wc-key-b" cx="418" cy="262" r="22" />
      <path className="wc-ok" d="M406 262 l8 9 l16 -18" />
      <path className="wc-join" d="M320 170 H380 V226" />
    </svg>
  );
}

export function DeviceArt({ kind }: { kind: "browser" | "laptop" | "phone" }) {
  return (
    <svg viewBox="0 0 120 90" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      {kind === "browser" ? (
        <>
          <rect x="10" y="14" width="100" height="62" rx="6" />
          <path d="M10 28 H110" />
          <circle cx="20" cy="21" r="1.6" />
          <circle cx="27" cy="21" r="1.6" />
          <rect x="30" y="40" width="60" height="22" rx="4" />
          <path d="M38 51 H62" />
        </>
      ) : kind === "laptop" ? (
        <>
          <rect x="22" y="14" width="76" height="50" rx="5" />
          <path d="M10 72 H110 L102 64 H18 Z" />
          <path d="M38 32 H82 M38 42 H70" />
        </>
      ) : (
        <>
          <rect x="40" y="6" width="40" height="78" rx="8" />
          <path d="M54 12 H66" />
          <rect x="47" y="26" width="26" height="14" rx="3" />
          <path d="M50 52 H70 M50 60 H64" />
        </>
      )}
    </svg>
  );
}
