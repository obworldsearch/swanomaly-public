// The app version, injected by Vite from package.json (vite.config.ts). The tests and tools without Vite see the fallback.
declare const __APP_VERSION__: string | undefined;

export const VERSION: string = typeof __APP_VERSION__ === "string" ? __APP_VERSION__ : "0.1.0";

// True only in a build whose shell has the updater (ADR 0070): without it every update check fails, so none is offered.
declare const __UPDATER_BUILT__: boolean | undefined;

export const UPDATER_BUILT: boolean = typeof __UPDATER_BUILT__ === "boolean" && __UPDATER_BUILT__;
