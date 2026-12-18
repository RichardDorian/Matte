import { Link, useLocation } from "@tanstack/react-router";
import { ArrowLeft, ArrowUpRight } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { BrandLogo } from "../components/brand-logo";
import { Footer } from "../components/footer";
import { ThemeToggle } from "../components/theme-toggle";
import { markPageNoIndex, updateSeoMetadata } from "../seo";
import type { SiteLocale } from "../seo-content";

const locales = new Set<SiteLocale>(["en", "fr", "es"]);

export function NotFound() {
  const { t, i18n } = useTranslation();
  const { pathname } = useLocation();
  const requestedLocale = pathname.split("/")[1] as SiteLocale;
  const locale = locales.has(requestedLocale) ? requestedLocale : "en";

  useEffect(() => {
    void i18n.changeLanguage(locale).then(() => {
      updateSeoMetadata(locale);
      document.title = i18n.t("notFoundTitle");
      markPageNoIndex();
    });
  }, [i18n, locale]);

  return (
    <>
      <header className="navigation not-found-navigation">
        <Link to="/$locale/" params={{ locale }} aria-label="Matte">
          <BrandLogo />
        </Link>
        <nav aria-label={t("navigation")}>
          <ThemeToggle />
        </nav>
      </header>
      <main className="not-found-page">
        <div className="not-found-orbit" aria-hidden="true">
          <span>404</span>
          <i />
        </div>
        <p className="project-kicker">
          <span />
          {t("notFoundKicker")}
        </p>
        <h1>{t("notFoundTitle")}</h1>
        <p className="not-found-copy">{t("notFoundBody")}</p>
        <div className="not-found-actions">
          <Link className="not-found-primary" to="/$locale/" params={{ locale }}>
            <ArrowLeft size={16} aria-hidden="true" /> {t("notFoundHome")}
          </Link>
          <Link className="not-found-secondary" to="/$locale/features/" params={{ locale }}>
            {t("featureGuide")} <ArrowUpRight size={15} aria-hidden="true" />
          </Link>
        </div>
      </main>
      <Footer />
    </>
  );
}
