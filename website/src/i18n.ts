import i18n from "i18next";
import { initReactI18next } from "react-i18next";

void i18n.use(initReactI18next).init({
  resources: {
    en: {
      translation: {
        language: "Language",
        navigation: "Main navigation",
        footerProject: "Project",
        footerLegal: "Information",
        privacy: "Privacy policy",
        cookies: "Cookie policy",
        legal: "Legal notice",
        terms: "Terms of use",
        back: "Back to Matte",
        navStart: "Start",
        navScreen: "Discover",
        caption: "An open-source TV OS",
        status: "Experimental project",
        heading: "A little less between you and your TV.",
        description:
          "Matte is a small Linux system for your TV. Made for a remote, your own media, and the screen in your living room.",
        releases: "Try Matte",
        source: "View on GitHub",
        screenshot: "The Matte home screen",
        imageNote: "The Matte home screen, shown with demo artwork.",
        featureOne: "Your films, your music",
        detailOne: "Play files from a drive or your Jellyfin server.",
        featureTwo: "Made for the TV",
        detailTwo: "A simple interface built for the big screen and a remote.",
        featureThree: "Open by design",
        detailThree: "Built on Linux. Open source, from the system to the apps.",
        footer: "Built for the living room.",
      },
    },
    fr: {
      translation: {
        language: "Langue",
        navigation: "Navigation principale",
        footerProject: "Projet",
        footerLegal: "Informations",
        privacy: "Politique de confidentialité",
        cookies: "Politique des cookies",
        legal: "Mentions légales",
        terms: "Conditions d’utilisation",
        back: "Retour à Matte",
        navStart: "Début",
        navScreen: "Découvrir",
        caption: "Un OS TV open source",
        status: "Projet expérimental",
        heading: "Moins de choses entre vous et votre télé.",
        description:
          "Matte est un petit système Linux pour votre télé. Pensé pour la télécommande, vos médias et votre salon.",
        releases: "Essayer Matte",
        source: "Voir sur GitHub",
        screenshot: "L’écran d’accueil de Matte",
        imageNote: "L’écran d’accueil de Matte, avec des images de démonstration.",
        featureOne: "Vos films, votre musique",
        detailOne: "Lisez les fichiers d’un disque ou de votre serveur Jellyfin.",
        featureTwo: "Pensé pour la télé",
        detailTwo: "Une interface simple pour le grand écran et la télécommande.",
        featureThree: "Ouvert par nature",
        detailThree: "Basé sur Linux. Open source, du système aux applications.",
        footer: "Pensé pour le salon.",
      },
    },
    es: {
      translation: {
        language: "Idioma",
        navigation: "Navegación principal",
        footerProject: "Proyecto",
        footerLegal: "Información",
        privacy: "Política de privacidad",
        cookies: "Política de cookies",
        legal: "Aviso legal",
        terms: "Condiciones de uso",
        back: "Volver a Matte",
        navStart: "Inicio",
        navScreen: "Descubrir",
        caption: "Un sistema operativo de código abierto para TV",
        status: "Proyecto experimental",
        heading: "Menos cosas entre tú y tu tele.",
        description:
          "Matte es un pequeño sistema Linux para tu tele. Pensado para el mando, tus contenidos y tu salón.",
        releases: "Probar Matte",
        source: "Ver en GitHub",
        screenshot: "La pantalla de inicio de Matte",
        imageNote: "La pantalla de inicio de Matte, con imágenes de demostración.",
        featureOne: "Tus películas, tu música",
        detailOne: "Reproduce archivos de un disco o de tu servidor Jellyfin.",
        featureTwo: "Hecho para la tele",
        detailTwo: "Una interfaz sencilla para la pantalla grande y el mando.",
        featureThree: "Abierto por diseño",
        detailThree: "Basado en Linux. Código abierto, del sistema a las aplicaciones.",
        footer: "Pensado para el salón.",
      },
    },
  },
  lng: "en",
  fallbackLng: "en",
  interpolation: { escapeValue: false },
});

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

export default i18n;
