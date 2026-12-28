// The stage: the 3D scenes of the public apps, their data types and the plain-word facts of each mainnet simulation.
export { Beat, SimTile, Stage, StageRoot, Story, useStageRoot, type StageProps, type StoryProps, type StoryShape } from "./Stage.tsx";
export type { SceneBlock, SceneModel, ScenePerson, SceneSpec, SceneStar } from "./scenes.ts";
export type { SimKind } from "./engine.ts";
export { GENESIS, SIMS, simByCode, simOf, type SimInfo } from "./sims.ts";
export { net, type Weights } from "./shapes.ts";
