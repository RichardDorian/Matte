import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import {
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import matteIntro from "./assets/matte-intro.svg";
import "./i18n";
import "./style.css";

function Home() {
  const { t, i18n } = useTranslation();

  return (
    <main className="intro">
      <div className="signal" aria-hidden="true" />
      <img className="mark" src={matteIntro} alt={t("title")} />
      <p className="caption">{t("caption")}</p>
      <label className="language">
        {t("language")}{" "}
        <select
          value={i18n.language}
          onChange={(event) => void i18n.changeLanguage(event.target.value)}
        >
          <option value="en">English</option>
          <option value="fr">Français</option>
          <option value="es">Español</option>
        </select>
      </label>
    </main>
  );
}

const rootRoute = createRootRoute({ component: Outlet });
const indexRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });
const router = createRouter({ routeTree: rootRoute.addChildren([indexRoute]) });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
