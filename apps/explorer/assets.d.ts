// Font files imported only to learn the address the build gives them (see app/layout.tsx, font preloads).
declare module "*.woff2" {
  const url: string | { src: string };
  export default url;
}
