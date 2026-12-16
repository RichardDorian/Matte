import { useEffect } from "react";
import { Link, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Footer } from "../components/footer";
import { updateSeoMetadata } from "../seo";
import type { SiteLocale } from "../seo-content";
import { ThemeToggle } from "../components/theme-toggle";

export function Policy({ title }: { title: string }) {
  const { t } = useTranslation();
  const { locale = "en" } = useParams({ strict: false });
  useEffect(() => {
    document.title = `${t(title)} | Matte`;
    let robots = document.querySelector<HTMLMetaElement>('meta[name="robots"]');
    if (!robots) {
      robots = document.createElement("meta");
      robots.name = "robots";
      document.head.appendChild(robots);
    }
    robots.content = "noindex, nofollow";
    return () => {
      robots.remove();
      updateSeoMetadata(locale as SiteLocale);
    };
  }, [locale, t, title]);

  return (
    <>
      <main className="policy">
        <div className="policy-header">
          <ThemeToggle />
        </div>
        <Link to="/$locale/" params={{ locale }} className="policy-back">
          ← {t("back")}
        </Link>
        <h1>{t(title)}</h1>
        <p>
          Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed vitae justo non neque
          consequat tincidunt.
        </p>
      </main>
      <Footer />
    </>
  );
}
