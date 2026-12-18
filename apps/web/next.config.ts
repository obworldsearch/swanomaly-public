// Website configuration (§17.2, §17.9). The CSP with its per-request nonce is set in proxy.ts.
import type { NextConfig } from "next";

const config: NextConfig = {
  poweredByHeader: false,
  // No image optimisation: it would need sharp and libvips (LGPL, outside §22.3).
  images: { unoptimized: true },
  reactStrictMode: true,
  // The shared packages ship TypeScript sources.
  transpilePackages: ["@swanomaly/i18n", "@swanomaly/sdk", "@swanomaly/seal", "@swanomaly/ui"],
  async rewrites() {
    return [{ source: "/.well-known/security.txt", destination: "/security-txt" }];
  },
  async headers() {
    return [
      {
        source: "/:path*",
        headers: [
          { key: "Strict-Transport-Security", value: "max-age=63072000; includeSubDomains; preload" },
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
          { key: "X-Frame-Options", value: "DENY" },
          { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=(), payment=()" },
        ],
      },
    ];
  },
};

export default config;
