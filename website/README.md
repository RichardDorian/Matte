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

The public pages use language tags in their URLs: `/en/`, `/fr/`, and `/es/`. The former `/fr-fr/` path redirects to `/fr/`. Serve the generated files in `dist/` and redirect unknown application routes to `index.html` when needed so the localized 404 page can render.

Set `VITE_SITE_URL` to the public site origin at build time to generate absolute canonical links and `sitemap.xml`:

```sh
VITE_SITE_URL=https://example.com pnpm build
```

Replace the example origin with the final domain before deployment. Without it, the build leaves out the sitemap and absolute canonical links. The sitemap includes the home page and feature guide in each language, with hreflang alternates. Policy pages and the 404 page are marked `noindex` until the project operator and hosting details have been reviewed for publication. The user feature guide is available at `/en/features/`; technical documentation links to the main GitHub repository.

## Privacy preferences

The website has no analytics or advertising integrations and sets no HTTP cookies. The theme preference is stored in browser local storage; no consent panel is needed.

## Security

`public/_headers` configures a restrictive Content Security Policy and standard browser security headers for static hosts that support the `_headers` format, including Cloudflare Pages and Netlify. For another host, configure the same response headers in its deployment settings. The site has no API, login, forms, third-party scripts or embedded media.
