// The data of the scenes that tell the story of a page, read together.
import { DRAWN, inDraw, readAddresses, readBlocks, readModels, readStars, readTables, sceneBlocks, sceneCrowd, sceneModels } from "./chain.ts";
import { MINED_TABLES } from "./site.ts";

/** The page does not wait for a slow chain: after this long it goes out with what it has. */
const PATIENCE_MS = 2_500;
const patient = <T>(p: Promise<T | null>): Promise<T | null> => Promise.race([p.catch(() => null), new Promise<null>((done) => setTimeout(() => done(null), PATIENCE_MS))]);

export async function readStory() {
  const [blocks, tables, addresses, models, stars] = await Promise.all([patient(readBlocks()), patient(readTables()), patient(readAddresses()), patient(readModels()), patient(readStars())]);
  return {
    tip: blocks?.[0] ?? null,
    tables,
    /** Tables in the draw, from the registry, else the list kept by the site. */
    drawn: tables ? inDraw(tables).map((t) => ({ id: t.table_id, code: t.code, name: t.name })) : MINED_TABLES.map((t) => ({ id: t.id, code: t.code, name: t.name })),
    addresses,
    /** Stars searched so far; null when the explorer does not answer. The page fetches the stars themselves later. */
    stars: stars?.length ? stars.length : null,
    lessons: models ? models.list.reduce((a, m) => a + m.model.version, 0) : null,
    exam: models ? { done: (models.height % models.window) + 1, window: models.window } : null,
    scene: {
      blocks: blocks ? sceneBlocks(blocks.slice(0, DRAWN), tables) : [],
      people: addresses ? sceneCrowd(addresses) : [],
      models: models ? sceneModels(models, tables) : [],
    },
  };
}
export type StoryData = Awaited<ReturnType<typeof readStory>>;
