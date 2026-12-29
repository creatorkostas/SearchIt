// Optional standalone copy. GitHub Pages can serve docs/ directly.
import { readFileSync, mkdirSync, writeFileSync } from 'node:fs';

const docs = new URL('../docs/', import.meta.url);
const output = new URL('../target/homepages/', import.meta.url);
const read = file => readFileSync(new URL(file, docs), 'utf8');
const inline = (file, type) => {
  const data = readFileSync(new URL(file, docs)).toString('base64');
  return `data:${type};base64,${data}`;
};
const fonts = ['geist', 'source-serif'].map(name => read(`assets/${name}-license.txt`)).join('\n');
const css = read('site.css')
  .replaceAll('assets/geist.woff2', () => inline('assets/geist.woff2', 'font/woff2'))
  .replaceAll('assets/source-serif.woff2', () => inline('assets/source-serif.woff2', 'font/woff2'))
  .replaceAll('assets/meadow.webp', () => inline('assets/meadow.webp', 'image/webp'));
const js = read('site.js');
mkdirSync(output, { recursive: true });

const html = read('index.html')
  .replaceAll(/assets\/[\w-]+\.webp/g, file => inline(file, 'image/webp'))
  .replaceAll('assets/searchit.svg', () => inline('assets/searchit.svg', 'image/svg+xml'))
  .replace('<link rel="stylesheet" href="site.css">', () => `<style>\n${css}\n</style>`)
  .replace('<script defer src="site.js"></script>', () => `<!-- Font licenses\n${fonts}\n-->`)
  .replace('</body>', () => `<script>\n${js}\n</script>\n</body>`);
const dest = new URL('index.html', output);
writeFileSync(dest, html);
console.log(dest.href);
