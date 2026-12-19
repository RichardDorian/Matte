import { defineConfig, loadEnv, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { policySlugs, policyTitles, seoPages, type SiteLocale } from "./src/seo-content.ts";

const localizedSeo = Object.values(seoPages);
type SeoPage = (typeof localizedSeo)[number];
type RenderPage = {
  language: string;
  imageAlt: string;
  path: string;
  title: string;
  description: string;
};

function escapeHtml(value: string) {
  return value.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
}

function staticSeo(siteUrl: string | undefined): Plugin {
  return {
    name: "matte-static-seo",
    apply: "build",
    generateBundle: {
      order: "post",
      handler(_, bundle) {
        const index = bundle["index.html"];
        if (!index || index.type !== "asset") return;
        const baseHtml = String(index.source);
        const createHtml = (page: RenderPage, noindex = false) => {
          const alternates =
            noindex || !siteUrl
              ? []
              : localizedSeo
                  .map(({ language, path }) => {
                    const targetPath = page.path.endsWith("/features/") ? `${path}features/` : path;
                    const href = siteUrl ? `${siteUrl}${targetPath}` : targetPath;
                    return `<link rel="alternate" hreflang="${language}" href="${escapeHtml(href)}" />`;
                  })
                  .concat(
                    `<link rel="alternate" hreflang="x-default" href="${escapeHtml(siteUrl ? `${siteUrl}/en/` : "/en/")}" />`,
                  );
          const canonical =
            siteUrl && !noindex
              ? `<link rel="canonical" href="${escapeHtml(`${siteUrl}${page.path}`)}" />`
              : "";
          const absoluteImage = siteUrl ? `${siteUrl}/matte-home.webp` : "/matte-home.webp";
          const head = [
            `<meta name="description" content="${escapeHtml(page.description)}" />`,
            noindex ? '<meta name="robots" content="noindex,follow" />' : "",
            canonical,
            ...alternates,
            '<meta property="og:type" content="website" />',
            `<meta property="og:locale" content="${page.language.replace("-", "_")}" />`,
            `<meta property="og:title" content="${escapeHtml(page.title)}" />`,
            `<meta property="og:description" content="${escapeHtml(page.description)}" />`,
            `<meta property="og:image" content="${escapeHtml(absoluteImage)}" />`,
            `<meta property="og:image:alt" content="${escapeHtml(page.imageAlt)}" />`,
            '<meta name="twitter:card" content="summary_large_image" />',
            `<meta name="twitter:title" content="${escapeHtml(page.title)}" />`,
            `<meta name="twitter:description" content="${escapeHtml(page.description)}" />`,
            `<meta name="twitter:image" content="${escapeHtml(absoluteImage)}" />`,
            `<meta name="twitter:image:alt" content="${escapeHtml(page.imageAlt)}" />`,
          ].filter(Boolean);
          return baseHtml
            .replace('<html lang="en">', `<html lang="${page.language}">`)
            .replace(/<title>.*?<\/title>/, `<title>${escapeHtml(page.title)}</title>`)
            .replace("</head>", `${head.join("\n    ")}\n  </head>`);
        };

        for (const page of localizedSeo) {
          this.emitFile({
            type: "asset",
            fileName: `${page.path.slice(1)}index.html`,
            source: createHtml(page),
          });
        }

        for (const [locale, page] of Object.entries(seoPages) as [SiteLocale, SeoPage][]) {
          policySlugs.forEach((slug, index) => {
            const policy = {
              ...page,
              path: `${page.path}${slug}/`,
              title: `${policyTitles[locale][index]} | Matte`,
              description: page.description,
            };
            this.emitFile({
              type: "asset",
              fileName: `${policy.path.slice(1)}index.html`,
              source: createHtml(policy, true),
            });
          });
          const featurePage = {
            ...page,
            path: `${page.path}features/`,
            title: page.featuresTitle,
            description: page.featuresDescription,
          };
          this.emitFile({
            type: "asset",
            fileName: `${featurePage.path.slice(1)}index.html`,
            source: createHtml(featurePage),
          });
        }

        if (siteUrl) {
          const urls = localizedSeo
            .flatMap(({ path }) => {
              const pagePaths = [path, `${path}features/`];
              return pagePaths.map((pagePath) => {
                const alternates = localizedSeo
                  .map(({ language: alternateLanguage, path: alternatePath }) => {
                    const target = pagePath.endsWith("features/")
                      ? `${alternatePath}features/`
                      : alternatePath;
                    return `<xhtml:link rel="alternate" hreflang="${alternateLanguage}" href="${siteUrl}${target}" />`;
                  })
                  .join("");
                return `  <url><loc>${siteUrl}${pagePath}</loc>${alternates}<xhtml:link rel="alternate" hreflang="x-default" href="${siteUrl}${pagePath.endsWith("features/") ? "/en/features/" : "/en/"}" /></url>`;
              });
            })
            .join("\n");
          const sitemap = [
            '<?xml version="1.0" encoding="UTF-8"?>',
            '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">',
            urls,
            "</urlset>",
            "",
          ].join("\n");
          this.emitFile({ type: "asset", fileName: "sitemap.xml", source: sitemap });
          this.emitFile({
            type: "asset",
            fileName: "robots.txt",
            source: `User-agent: *\nAllow: /\nSitemap: ${siteUrl}/sitemap.xml\n`,
          });
        }
      },
    },
  };
}

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, ".", "");
  const configuredUrl = env.VITE_SITE_URL?.trim();
  let siteUrl: string | undefined;

  if (configuredUrl) {
    const parsedUrl = new URL(configuredUrl);
    if (!/^https?:$/.test(parsedUrl.protocol) || parsedUrl.search || parsedUrl.hash) {
      throw new Error("VITE_SITE_URL must be an http(s) site origin without query or hash");
    }
    siteUrl = parsedUrl.origin;
  }

  // Set VITE_SITE_URL to the deployed origin to emit absolute canonicals and sitemap.xml.
  return {
    plugins: [react(), tailwindcss(), staticSeo(siteUrl)],
  };
});
