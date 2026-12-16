import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Footer } from "../components/footer";

export function Policy({ title }: { title: string }) {
  const { t } = useTranslation();

  return (
    <>
      <main className="policy">
        <Link to="/" className="policy-back">
          ← {t("back")}
        </Link>
        <h1>{t(title)}</h1>
      </main>
      <Footer />
    </>
  );
}
