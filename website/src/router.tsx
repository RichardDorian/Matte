import { createRootRoute, createRoute, createRouter, Outlet } from "@tanstack/react-router";
import { Home } from "./pages/home";
import { Policy } from "./pages/policy";

const rootRoute = createRootRoute({ component: Outlet });
const indexRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });
const privacyRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/privacy",
  component: () => <Policy title="privacy" />,
});
const cookiesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/cookies",
  component: () => <Policy title="cookies" />,
});
const legalRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/legal",
  component: () => <Policy title="legal" />,
});
const termsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terms",
  component: () => <Policy title="terms" />,
});

export const router = createRouter({
  routeTree: rootRoute.addChildren([
    indexRoute,
    privacyRoute,
    cookiesRoute,
    legalRoute,
    termsRoute,
  ]),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
