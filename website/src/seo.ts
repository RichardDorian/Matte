import { seoPages, type SiteLocale } from "./seo-content";

export { seoPages, type SiteLocale } from "./seo-content";

function siteUrl(path: string): string {
  const configuredOrigin = import.meta.env.VITE_SITE_URL?.trim();
  return new URL(path, configuredOrigin || window.location.origin).toString();
}

function setMeta(attribute: "name" | "property", key: string, value: string) {
  let element = document.head.querySelector<HTMLMetaElement>(`meta[${attribute}="${key}"]`);
  if (!element) {
    element = document.createElement("meta");
    element.setAttribute(attribute, key);
    document.head.append(element);
  }
  element.content = value;
}

function setLink(rel: string, href: string, hreflang?: string) {
  const selector = hreflang ? `link[rel="${rel}"][hreflang="${hreflang}"]` : `link[rel="${rel}"]`;
  let element = document.head.querySelector<HTMLLinkElement>(selector);
  if (!element) {
    element = document.createElement("link");
    element.rel = rel;
    if (hreflang) element.hreflang = hreflang;
    document.head.append(element);
  }
  element.href = href;
}

export function updateSeoMetadata(locale: SiteLocale, pageKind: "home" | "features" = "home") {
  const page = seoPages[locale];
  const title = pageKind === "features" ? page.featuresTitle : page.title;
  const description = pageKind === "features" ? page.featuresDescription : page.description;
  const imageAlt = page.imageAlt;
  const path = pageKind === "features" ? `${page.path}features/` : page.path;
  document.documentElement.lang = page.language;
  document.title = title;
  document.head.querySelector('meta[name="robots"]')?.remove();

  setMeta("name", "description", description);
  setMeta("property", "og:type", "website");
  setMeta("property", "og:title", title);
  setMeta("property", "og:description", description);
  setMeta("property", "og:locale", page.language.replace("-", "_"));
  setMeta("property", "og:image", siteUrl("/matte-home.webp"));
  setMeta("property", "og:image:alt", imageAlt);
  setMeta("name", "twitter:card", "summary_large_image");
  setMeta("name", "twitter:title", title);
  setMeta("name", "twitter:description", description);
  setMeta("name", "twitter:image", siteUrl("/matte-home.webp"));
  setMeta("name", "twitter:image:alt", imageAlt);

  setLink("canonical", siteUrl(path));
  for (const alternate of Object.values(seoPages)) {
    const alternatePath = pageKind === "features" ? `${alternate.path}features/` : alternate.path;
    setLink("alternate", siteUrl(alternatePath), alternate.language);
  }
  setLink("alternate", siteUrl(seoPages.en.path), "x-default");
}

export function markPageNoIndex() {
  setMeta("name", "robots", "noindex,follow");
  document.head.querySelector('link[rel="canonical"]')?.remove();
  document.head
    .querySelectorAll('link[rel="alternate"][hreflang]')
    .forEach((link) => link.remove());
}
