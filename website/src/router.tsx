import {
  createRootRoute,
  createRoute,
  createRouter,
  notFound,
  Outlet,
  redirect,
} from "@tanstack/react-router";
import i18n from "./i18n";
import { updateSeoMetadata } from "./seo";
import type { SiteLocale } from "./seo-content";
import { Home } from "./pages/home";
import { Policy } from "./pages/policy";

const languages: Record<string, string> = { en: "en", "fr-fr": "fr", es: "es" };
const rootRoute = createRootRoute({ component: Outlet });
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
    updateSeoMetadata(params.locale as SiteLocale);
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

export const router = createRouter({
  trailingSlash: "always",
  routeTree: rootRoute.addChildren([
    indexRoute,
    localeRoute.addChildren([homeRoute, privacyRoute, cookiesRoute, legalRoute, termsRoute]),
  ]),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
