// The Generative Wax Seal (§16.8), SVG renderer of @swanomaly/seal, embossed by the page's relief
// filter (EmbossDefs). The SVG is built from the block hash, height and table id only (validated by
// the generator), never from free text. Server component: the rim id is derived from the hash and
// size, so several seals on one page keep their own rim path.
import { renderSvg, sealParams } from "@swanomaly/seal";

export function Seal({ hash, height, tableId, size = 360, light = true }: { hash: string; height: number; tableId: number; size?: number; light?: boolean }) {
  let svg: string;
  try {
    const uid = `${hash.slice(0, 12)}-${size}`;
    svg = renderSvg(sealParams(hash, height, tableId), size).replaceAll('id="rim"', `id="rim-${uid}"`).replaceAll('href="#rim"', `href="#rim-${uid}"`);
  } catch {
    return <div role="status" className="skeleton aspect-square w-full" aria-label="Seal unavailable" />;
  }
  return <div className={`seal seal-emboss ${light ? "seal-light" : ""}`} role="img" aria-label={`Seal of block ${height}`} dangerouslySetInnerHTML={{ __html: svg }} />;
}
