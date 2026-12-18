// The theme script runs before paint with the request's CSP nonce: the stored choice, else the
// system preference (Ink is dark, Paper light, §17.1).
export const THEME_SCRIPT = `(function(){try{var t=localStorage.getItem("theme");if(t!=="ink"&&t!=="paper"){t=matchMedia("(prefers-color-scheme: light)").matches?"paper":"ink";}document.documentElement.dataset.theme=t;}catch(e){document.documentElement.dataset.theme="ink";}})();`;
