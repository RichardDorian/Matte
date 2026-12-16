import { useTranslation } from "react-i18next";
import matteIntro from "../assets/matte-intro.svg";
import { Television } from "../components/television";

export function Home() {
  const { t } = useTranslation();

  return (
    <>
      <div className="intro" aria-hidden="true">
        <div className="signal" />
        <img className="intro-mark" src={matteIntro} alt="" />
      </div>
      <main className="tv-scroll">
        <div className="tv-stage">
          <Television alt={t("screenshot")} />
        </div>
      </main>
    </>
  );
}
