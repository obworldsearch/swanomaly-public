// The app version, injected by Vite from package.json (vite.config.ts). The tests and tools without Vite see the fallback.
declare const __APP_VERSION__: string | undefined;

export const VERSION: string = typeof __APP_VERSION__ === "string" ? __APP_VERSION__ : "0.1.0";
