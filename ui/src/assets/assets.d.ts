// Vite turns imported assets into their served URLs.
declare module "*.svg" {
  const url: string;
  export default url;
}
