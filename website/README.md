# Matte website

Independent React application. Requires Node.js 22.13+ and pnpm 12.

```sh
pnpm install --frozen-lockfile
pnpm dev
pnpm build
pnpm lint
pnpm format:check
pnpm preview
```

Run these commands from `website/`. The build produces static files in `dist/`; it does not depend on the OS build.

## SEO and deployment

The public pages are `/en/`, `/fr-fr/`, and `/es/`. Serve the generated files in `dist/` and redirect unknown application routes to `index.html` when needed.

Set `VITE_SITE_URL` to the public site origin at build time to generate absolute canonical links and `sitemap.xml`:

```sh
VITE_SITE_URL=https://example.com pnpm build
```

TODO: replace the example origin with the final domain before deployment. Without it, the build leaves out the sitemap and absolute canonical links. The policy pages contain placeholder text and are marked `noindex`; replace the text before publication.
