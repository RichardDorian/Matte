import { useTranslation } from "react-i18next";
import matteIntro from "../assets/matte-intro.svg";
import { LanguageSelect } from "../components/language-select";

export function Home() {
  const { t } = useTranslation();

  return (
    <main className="intro">
      <div className="signal" aria-hidden="true" />
      <h1 className="mark">
        <img src={matteIntro} alt={t("title")} />
      </h1>
      <p className="caption">{t("caption")}</p>
      <LanguageSelect />
    </main>
  );
}
