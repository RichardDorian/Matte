import {
  createRootRoute,
  createRoute,
  createRouter,
  notFound,
  Outlet,
  redirect,
} from "@tanstack/react-router";
import { useEffect } from "react";
import i18n from "./i18n";
import { updateSeoMetadata } from "./seo";
import type { SiteLocale } from "./seo-content";
import { Home } from "./pages/home";
import { Policy } from "./pages/policy";
import { FeatureGuide } from "./pages/feature-guide";
import { NotFound } from "./pages/not-found";

const languages: Record<string, SiteLocale> = { en: "en", fr: "fr", es: "es" };
const rootRoute = createRootRoute({ component: Outlet, notFoundComponent: NotFound });
const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  beforeLoad: () => {
    throw redirect({ to: "/$locale/", params: { locale: "en" } });
  },
});
const localeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/$locale",
  beforeLoad: async ({ params }) => {
    const language = languages[params.locale];
    if (!language) throw notFound();
    await i18n.changeLanguage(language);
    updateSeoMetadata(language);
  },
  component: Outlet,
});
const homeRoute = createRoute({ getParentRoute: () => localeRoute, path: "/", component: Home });
const privacyRoute = createRoute({
  getParentRoute: () => localeRoute,
  path: "/privacy",
  component: () => <Policy title="privacy" />,
});
const cookiesRoute = createRoute({
  getParentRoute: () => localeRoute,
  path: "/cookies",
  component: () => <Policy title="cookies" />,
});
const legalRoute = createRoute({
  getParentRoute: () => localeRoute,
  path: "/legal",
  component: () => <Policy title="legal" />,
});
const termsRoute = createRoute({
  getParentRoute: () => localeRoute,
  path: "/terms",
  component: () => <Policy title="terms" />,
});
const featuresRoute = createRoute({
  getParentRoute: () => localeRoute,
  path: "/features",
  component: FeatureGuide,
});
const legacyFrenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/fr-fr/$",
  component: LegacyFrenchRedirect,
});

function LegacyFrenchRedirect() {
  useEffect(() => {
    const url = new URL(window.location.href);
    url.pathname = url.pathname.replace(/^\/fr-fr(?=\/|$)/, "/fr");
    window.location.replace(url.toString());
  }, []);
  return null;
}

export const router = createRouter({
  trailingSlash: "always",
  routeTree: rootRoute.addChildren([
    indexRoute,
    legacyFrenchRoute,
    localeRoute.addChildren([
      homeRoute,
      privacyRoute,
      cookiesRoute,
      legalRoute,
      termsRoute,
      featuresRoute,
    ]),
  ]),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
