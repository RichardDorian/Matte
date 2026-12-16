import i18n from "i18next";
import { initReactI18next } from "react-i18next";

void i18n.use(initReactI18next).init({
  resources: {
    en: { translation: { title: "Matte", language: "Language" } },
    fr: { translation: { title: "Matte", language: "Langue" } },
    es: { translation: { title: "Matte", language: "Idioma" } },
  },
  lng: "en",
  fallbackLng: "en",
  interpolation: { escapeValue: false },
});

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

export default i18n;
