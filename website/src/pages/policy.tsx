import { useEffect } from "react";
import { Link, useParams } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Footer } from "../components/footer";
import { updateSeoMetadata } from "../seo";
import type { SiteLocale } from "../seo-content";
import { ThemeToggle } from "../components/theme-toggle";

const sections: Record<string, string[]> = {
  privacy: ["privacyIntro", "privacyData", "privacyThirdParty", "privacyRights", "privacyContact"],
  cookies: ["cookiesIntro", "cookiesStorage", "cookiesChoice", "cookiesThirdParty"],
  legal: ["legalOperator", "legalHosting", "legalCopyright", "legalContact"],
  terms: ["termsScope", "termsLicense", "termsAvailability", "termsLiability", "termsChanges"],
};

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
    robots.content = "noindex, follow";
    return () => {
      robots?.remove();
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
        <p className="project-kicker policy-kicker">
          <span />
          {t("policyKicker")}
        </p>
        <h1>{t(title)}</h1>
        <div className="policy-content">
          {sections[title].map((key, index) => (
            <section key={key}>
              <span className="policy-number">{String(index + 1).padStart(2, "0")}</span>
              <div>
                <h2>{t(`${key}Title`)}</h2>
                <p>
                  {t(key)}
                  {key.endsWith("Contact") && (
                    <>
                      {" "}
                      <a href="mailto:matte@drichard.dev">matte@drichard.dev</a>
                    </>
                  )}
                </p>
              </div>
            </section>
          ))}
          <p className="policy-note">{t("policyLastUpdated")}</p>
        </div>
      </main>
      <Footer />
    </>
  );
}
