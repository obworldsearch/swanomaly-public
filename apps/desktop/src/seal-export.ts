// Seal exports of the Seal Collection (§17.3): the seal as SVG or PNG, and an A3 print-ready poster
// that carries the block height, the date and the family only. Pure string building, unit-tested.

/** A3 portrait in millimetres. */
export const A3 = { width: 297, height: 420 } as const;

const escapeXml = (s: string) => s.replace(/[<>&"']/g, (c) => ({ "<": "&lt;", ">": "&gt;", "&": "&amp;", '"': "&quot;", "'": "&apos;" })[c]!);

/** A standalone SVG file of the seal (with the XML namespace and its own size). */
export function standaloneSvg(sealSvg: string, size: number): string {
  let svg = sealSvg.trim();
  if (!/xmlns=/.test(svg)) svg = svg.replace(/^<svg/, '<svg xmlns="http://www.w3.org/2000/svg"');
  if (!/\swidth=/.test(svg.slice(0, svg.indexOf(">")))) svg = svg.replace(/^<svg/, `<svg width="${size}" height="${size}"`);
  return `<?xml version="1.0" encoding="UTF-8"?>\n${svg}\n`;
}

/** The seal's root element moved to (x, y) with a square size, inside another SVG. */
function placed(svg: string, x: number, y: number, size: number): string {
  const end = svg.indexOf(">");
  const open = svg.slice(0, end).replace(/\s(width|height|x|y)="[^"]*"/g, "");
  return `${open} x="${x}" y="${y}" width="${size}" height="${size}"${svg.slice(end)}`;
}

/**
 * The A3 poster: Paper background, the seal centred in the upper part, then the height, the UTC
 * date and the family name, in Ink. Vector throughout, so it prints sharp at any size. Fonts
 * fall back to the printer's sans-serif when Space Grotesk or Inter are not installed.
 */
export function posterSvg(sealSvg: string, info: { height: number; date: string; family: string }): string {
  const inner = placed(sealSvg.trim(), 38.5, 58, 220);
  const height = info.height.toLocaleString("en-US");
  return `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="${A3.width}mm" height="${A3.height}mm" viewBox="0 0 ${A3.width} ${A3.height}">
  <rect width="${A3.width}" height="${A3.height}" fill="#F6F5F1"/>
  <rect x="14" y="14" width="${A3.width - 28}" height="${A3.height - 28}" fill="none" stroke="#5B5F6B" stroke-width="0.35"/>
  ${inner}
  <text x="${A3.width / 2}" y="318" text-anchor="middle" fill="#0B0B0F" font-family="'Space Grotesk', Inter, sans-serif" font-weight="600" font-size="22">Block ${escapeXml(height)}</text>
  <text x="${A3.width / 2}" y="336" text-anchor="middle" fill="#5B5F6B" font-family="Inter, sans-serif" font-size="8">${escapeXml(info.date)}</text>
  <text x="${A3.width / 2}" y="350" text-anchor="middle" fill="#5B5F6B" font-family="Inter, sans-serif" font-size="8" letter-spacing="0.6">${escapeXml(info.family.toUpperCase())}</text>
</svg>
`;
}

/** A data URL of an SVG (the WebView's CSP allows data: images, not blob:). */
export function svgDataUrl(svg: string): string {
  return `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(svg)))}`;
}

/** Safe file names: letters, digits, dot, dash and underscore. */
export function fileName(...parts: Array<string | number>): string {
  return parts
    .map(String)
    .join("-")
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/-+/g, "-");
}

/** Renders an SVG to PNG (base64, no prefix) at `px` × `px` through a canvas. Browser only. */
export async function pngBase64(svg: string, px: number): Promise<string> {
  const img = new Image();
  img.decoding = "async";
  img.src = svgDataUrl(svg);
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = px;
  canvas.height = px;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("this view cannot draw images");
  ctx.drawImage(img, 0, 0, px, px);
  return canvas.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
}
