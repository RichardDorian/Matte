import i18n from "i18next";
import { initReactI18next } from "react-i18next";

void i18n.use(initReactI18next).init({
  resources: {
    en: {
      translation: {
        featureGuide: "Explore features",
        notFoundKicker: "Off the map",
        notFoundTitle: "This page wandered off.",
        notFoundBody:
          "The address may have changed, or the page may no longer be here. Let’s get you back to Matte.",
        notFoundHome: "Back to the home page",
        technicalDocs: "Technical documentation",
        featureGuideKicker: "Made for the living room",
        featureGuideTitle: "Your media, in one place.",
        featureGuideIntro:
          "Matte turns a small PC or Raspberry Pi into a TV box. Here is what you can do with it, and how the parts fit together.",
        featureExplore: "Explore the features",
        featureHomeTitle: "A screen made for the sofa.",
        featureHomeBody:
          "Navigate with a remote, a keyboard or a controller. Home keeps your apps and recently used media one button away, with focus designed for a TV across the room.",
        featureHomeNote:
          "HDMI-CEC lets a compatible TV remote control Matte. Bluetooth and USB remotes work too.",
        featureHomeAlt: "Matte home screen running in the QEMU virtual machine",
        featureHomeCaption: "Matte 0.3.1-beta.1 running in the QEMU virtual machine.",
        featureAppsTitle: "Add the apps you want.",
        featureAppsBody:
          "Files, Live TV, IPTV, discs, Settings and the App Store come with Matte. Install published apps from the store, including Jellyfin for your own server and Spotify through Encore.",
        featureAppsNote:
          "Apps are separate projects. Availability and sign-in requirements depend on each app.",
        featureAppsAlt: "Matte App Store open in the QEMU virtual machine",
        featureAppsCaption: "The App Store in Matte 0.3.1-beta.1, captured in QEMU.",
        featureFilesTitle: "Play what you already have.",
        featureFilesBody:
          "Browse USB and internal drives in Files. Watch films, listen to music or open a disc; connect Jellyfin to play your own library over the network.",
        featureFilesNote:
          "Supported drive formats include FAT32, exFAT, NTFS and ext4. Drives are mounted read-only by the system.",
        featureFilesAlt: "Matte Files browsing media on a drive in QEMU",
        featureFilesCaption: "Files browsing a media drive in Matte 0.3.1-beta.1 on QEMU.",
        featurePlaybackTitle: "A player that follows the film.",
        featurePlaybackBody:
          "Matte can match the TV refresh rate to a film and send HDR10 or HLG when the screen supports it. Choose audio and subtitle tracks, then resume where you stopped.",
        featurePlaybackNote:
          "Hardware decoding and HDR output depend on the board, graphics driver, TV and receiver.",
        featurePlaybackAlt: "Matte video player open in the QEMU virtual machine",
        featurePlaybackCaption:
          "A sample video playing in Matte 0.3.1-beta.1 on QEMU. The VM does not demonstrate hardware decoding.",
        featureLiveTitle: "Live TV with a guide.",
        featureLiveBody:
          "Add an IPTV playlist and its TV guide. Browse what's on, switch channels, pause a programme and rewind within the available live buffer.",
        featureLiveNote:
          "Matte reads M3U playlists and XMLTV guides. Channel availability comes from your provider.",
        featureLiveAlt: "Matte's IPTV playlist setup screen in QEMU",
        featureLiveCaption: "Adding an IPTV playlist in Matte 0.3.1-beta.1, captured in QEMU.",
        featurePictureSoundTitle: "Picture and sound, your way.",
        featurePictureSoundBody:
          "Choose a display mode, refresh-rate matching and HDR tone mapping. Send supported surround formats through HDMI, or select HDMI, analog, USB and Bluetooth audio outputs.",
        featurePictureSoundNote:
          "The formats available depend on the connected display, audio equipment and board.",
        featurePictureSoundAlt: "Matte display settings open in the QEMU virtual machine",
        featurePictureSoundCaption:
          "Display settings in Matte 0.3.1-beta.1, captured in QEMU; hardware capabilities vary.",
        featureDevicesTitle: "Connect the devices around your TV.",
        featureDevicesBody:
          "Use Ethernet or supported Wi-Fi, pair Bluetooth remotes and audio devices, and let HDMI-CEC connect Matte to your TV's remote and power state.",
        featureDevicesNote:
          "Wireless and graphics support vary by board. Check the compatibility notes before installing.",
        featureDevicesAlt: "Matte network and connected-device settings in QEMU",
        featureDevicesCaption: "Network settings in Matte 0.3.1-beta.1, captured in QEMU.",
        featureMoreKicker: "Still experimental",
        featureMoreTitle: "See what works on your hardware.",
        featureMoreBody:
          "Matte is in active development. Board support differs, and some features need a real TV, receiver or supported GPU. The project documentation lists current requirements and known limits.",
        footerDevelopers: "Developers",
        contributingGuide: "Full contribution guide",
        guideArchitecture: "System architecture",
        guideApps: "App development overview",
        guideAppStart: "App SDK quickstart",
        guideAppBuild: "App building and requirements",
        guideAppPackage: "Packaging and publishing apps",
        guideAppApi: "System API reference",
        guideLiveTv: "Live TV and providers",
        guideDebugBridge: "Development debug bridge",
        guidePolicies: "Hardware and system policies",
        guideDecisions: "Architecture decisions",
        policyKicker: "Site information",
        privacyIntroTitle: "Who runs this site",
        privacyIntro:
          "Matte is an open-source software project. This site introduces the project and links to its source and releases. It has no account, comment, or contact form.",
        privacyDataTitle: "Information handled by the site",
        privacyData:
          "The site stores your theme preference in your browser's local storage. The selected language is part of the page URL. These preferences are not sent to a Matte server. The hosting provider may process technical request data, such as an IP address, to deliver and secure the site; consult the provider's privacy notice for its retention practices.",
        privacyThirdPartyTitle: "External services",
        privacyThirdParty:
          "Links to GitHub and other services open their own websites. Those services apply their own privacy policies. This site does not embed analytics, advertising pixels or third-party media players.",
        privacyRightsTitle: "Your choices",
        privacyRights:
          "You can clear this site's local storage in your browser at any time; this also resets the selected theme. The site does not maintain user profiles.",
        privacyContactTitle: "Questions",
        privacyContact:
          "For questions or privacy requests, email Matte. Please do not send sensitive information through a public issue.",
        cookiesIntroTitle: "What the site stores",
        cookiesIntro:
          "This site does not set HTTP cookies. It stores the selected theme in browser local storage; the selected language is part of the page URL.",
        cookiesStorageTitle: "Local preferences",
        cookiesStorage:
          "The theme is stored under matte-theme in local storage and remains in this browser until site data is cleared. No consent record or optional cookie is stored.",
        cookiesChoiceTitle: "Change your choice",
        cookiesChoice:
          "There are no cookies to accept or reject. Clear this site's local storage to remove the saved theme preference.",
        cookiesThirdPartyTitle: "Third-party cookies",
        cookiesThirdParty:
          "External links may use cookies after you leave this site. Their operators control those cookies and explain them in their own policies.",
        policyLastUpdated: "Last reviewed: 18 December 2026.",
        legalOperatorTitle: "Project operator",
        legalOperator:
          "Matte is an open-source project maintained by its contributors. The project and issue tracker are hosted at github.com/RichardDorian/Matte. This site does not publish a postal address or a separate legal entity.",
        legalHostingTitle: "Hosting",
        legalHosting:
          "The website is a static application. Its hosting provider and the provider's registered business details depend on the deployment configuration. The project repository is the source of truth for the website code.",
        legalCopyrightTitle: "Copyright and licenses",
        legalCopyright:
          "Matte software is distributed under GPL-3.0-or-later. Website assets may have separate notices; see the repository and asset license files before reuse.",
        legalContactTitle: "Contact",
        legalContact:
          "For project questions or corrections, use the public issue tracker. For privacy and security reports, email Matte.",
        termsScopeTitle: "Scope",
        termsScope:
          "This website provides information about Matte, an experimental open-source operating system. Product capabilities and hardware support can change; consult the repository documentation and release notes before installing.",
        termsLicenseTitle: "Software and content",
        termsLicense:
          "The website does not change the license of Matte or its components. Software licenses are included in the repository. You are responsible for checking the applicable license before copying code or media.",
        termsAvailabilityTitle: "Availability",
        termsAvailability:
          "The website and linked services are provided as available. Links can change or become unavailable, and the project may update or remove information without notice.",
        termsLiabilityTitle: "Use at your own risk",
        termsLiability:
          "Matte is experimental. Images can contain defects and may not support your hardware. Review the installation instructions and back up your data before writing an image to a device.",
        termsChangesTitle: "Changes",
        termsChanges:
          "These terms describe the current website. They may be updated when the site or project changes. The date on this page indicates the latest review.",
        projectAboutKicker: "Meet Matte",
        projectAboutTitle: "A small system for the big screen.",
        projectAboutBody:
          "Matte turns a PC or Raspberry Pi into a TV box. It runs Linux and is built to be used with a remote.",
        projectSourceLink: "Explore the project",
        projectScreenshotAlt: "The Matte home screen",
        projectScreenshotCaption: "The home screen, shown with demo artwork.",
        projectFeaturesKicker: "What’s inside",
        projectFeaturesTitle: "Your media, on your TV.",
        projectFeatureMediaTitle: "Files and discs",
        projectFeatureMediaBody:
          "Watch films or listen to music from a drive or a disc. Connect Jellyfin to play your own library.",
        projectFeatureLiveTitle: "Live TV",
        projectFeatureLiveBody: "Browse channels and watch IPTV from your provider.",
        projectFeatureAppsTitle: "More apps",
        projectFeatureAppsBody: "Find and install apps from the App Store.",
        projectGetKicker: "Get started",
        projectGetTitle: "Try Matte.",
        projectGetBody:
          "Matte is experimental. Try it in a virtual machine or explore the available images for your hardware.",
        projectGetLink: "See releases",
        lightMode: "Switch to light mode",
        darkMode: "Switch to dark mode",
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
        navFeatures: "Features",
        navTry: "Try",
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
        featureGuide: "Découvrir les fonctions",
        notFoundKicker: "Hors piste",
        notFoundTitle: "Cette page s’est égarée.",
        notFoundBody:
          "L’adresse a peut-être changé, ou cette page n’existe plus. Retrouvons Matte.",
        notFoundHome: "Retour à l’accueil",
        technicalDocs: "Documentation technique",
        featureGuideKicker: "Pensé pour le salon",
        featureGuideTitle: "Vos médias, au même endroit.",
        featureGuideIntro:
          "Matte transforme un petit PC ou un Raspberry Pi en boîtier TV. Voici ce que vous pouvez en faire et comment ses fonctions s’articulent.",
        featureExplore: "Découvrir les fonctions",
        featureHomeTitle: "Un écran pensé pour le canapé.",
        featureHomeBody:
          "Naviguez avec une télécommande, un clavier ou une manette. L’écran d’accueil garde vos apps et vos médias récents à portée de bouton, avec une interface lisible à distance.",
        featureHomeNote:
          "HDMI-CEC permet d’utiliser la télécommande d’un téléviseur compatible. Les télécommandes USB et Bluetooth fonctionnent aussi.",
        featureHomeAlt: "Écran d’accueil de Matte lancé dans la machine virtuelle QEMU",
        featureHomeCaption: "Matte 0.3.1-beta.1 lancé dans la machine virtuelle QEMU.",
        featureAppsTitle: "Ajoutez les apps qui vous intéressent.",
        featureAppsBody:
          "Files, Live TV, IPTV, les disques, Settings et l’App Store sont inclus. Installez des apps publiées depuis le catalogue, dont Jellyfin pour votre propre serveur et Spotify via Encore.",
        featureAppsNote:
          "Les apps sont des projets séparés. Leur disponibilité et leurs conditions de connexion dépendent de chacune.",
        featureAppsAlt: "App Store de Matte ouvert dans la machine virtuelle QEMU",
        featureAppsCaption: "L’App Store de Matte 0.3.1-beta.1, capturé dans QEMU.",
        featureFilesTitle: "Lisez les médias que vous avez déjà.",
        featureFilesBody:
          "Parcourez les disques USB et internes avec Files. Regardez des films, écoutez de la musique ou ouvrez un disque ; connectez Jellyfin pour lire votre bibliothèque sur le réseau.",
        featureFilesNote:
          "Les formats pris en charge incluent FAT32, exFAT, NTFS et ext4. Le système monte les disques en lecture seule.",
        featureFilesAlt: "Files de Matte parcourt un disque dans QEMU",
        featureFilesCaption: "Files parcourt un disque média dans Matte 0.3.1-beta.1 sur QEMU.",
        featurePlaybackTitle: "Un lecteur qui suit le film.",
        featurePlaybackBody:
          "Matte peut adapter la fréquence du téléviseur au film et envoyer du HDR10 ou HLG si l’écran le permet. Choisissez les pistes audio et les sous-titres, puis reprenez la lecture où vous l’aviez arrêtée.",
        featurePlaybackNote:
          "Le décodage matériel et la sortie HDR dépendent de la carte, du pilote graphique, du téléviseur et de l’ampli.",
        featurePlaybackAlt: "Lecteur vidéo de Matte ouvert dans la machine virtuelle QEMU",
        featurePlaybackCaption:
          "Vidéo de démonstration lue dans Matte 0.3.1-beta.1 sur QEMU. La VM ne démontre pas le décodage matériel.",
        featureLiveTitle: "La télévision en direct avec un guide.",
        featureLiveBody:
          "Ajoutez une playlist IPTV et son guide TV. Parcourez les programmes en cours, changez de chaîne, mettez en pause et revenez en arrière dans la mémoire tampon disponible.",
        featureLiveNote:
          "Matte lit les playlists M3U et les guides XMLTV. Les chaînes dépendent de votre fournisseur.",
        featureLiveAlt: "Écran de configuration d’une liste IPTV dans Matte sur QEMU",
        featureLiveCaption: "Ajout d’une liste IPTV dans Matte 0.3.1-beta.1, capturé dans QEMU.",
        featurePictureSoundTitle: "L’image et le son à votre façon.",
        featurePictureSoundBody:
          "Choisissez un mode d’affichage, l’adaptation de la fréquence et le tone mapping HDR. Transmettez les formats surround compatibles en HDMI ou choisissez une sortie HDMI, analogique, USB ou Bluetooth.",
        featurePictureSoundNote:
          "Les formats disponibles dépendent de l’écran, de l’équipement audio et de la carte.",
        featurePictureSoundAlt:
          "Réglages d’affichage de Matte ouverts dans la machine virtuelle QEMU",
        featurePictureSoundCaption:
          "Réglages d’affichage de Matte 0.3.1-beta.1 dans QEMU ; les capacités varient selon le matériel.",
        featureDevicesTitle: "Reliez les appareils du salon.",
        featureDevicesBody:
          "Utilisez Ethernet ou un Wi-Fi pris en charge, associez télécommandes et appareils audio Bluetooth, et laissez HDMI-CEC relier Matte à la télécommande et à l’état du téléviseur.",
        featureDevicesNote:
          "La compatibilité sans fil et graphique dépend de la carte. Vérifiez les notes matérielles avant l’installation.",
        featureDevicesAlt: "Réglages réseau et appareils connectés de Matte dans QEMU",
        featureDevicesCaption: "Réglages réseau de Matte 0.3.1-beta.1, capturés dans QEMU.",
        featureMoreKicker: "Encore expérimental",
        featureMoreTitle: "Vérifiez la compatibilité avec votre matériel.",
        featureMoreBody:
          "Matte est en développement actif. La prise en charge varie selon les cartes et certaines fonctions nécessitent un vrai téléviseur, un ampli ou un GPU compatible. La documentation du projet détaille les prérequis et limites connus.",
        footerDevelopers: "Développeurs",
        contributingGuide: "Guide complet de contribution",
        guideArchitecture: "Architecture du système",
        guideApps: "Introduction au développement d’apps",
        guideAppStart: "Démarrage rapide du SDK",
        guideAppBuild: "Compilation et prérequis des apps",
        guideAppPackage: "Empaqueter et publier une app",
        guideAppApi: "Référence des API système",
        guideLiveTv: "Télévision en direct et fournisseurs",
        guideDebugBridge: "Pont de débogage pour le développement",
        guidePolicies: "Politiques matérielles et système",
        guideDecisions: "Décisions d’architecture",
        policyKicker: "Informations du site",
        privacyIntroTitle: "Responsable du site",
        privacyIntro:
          "Matte est un projet logiciel open source. Ce site le présente et renvoie vers son code source et ses versions. Il ne propose ni compte, ni commentaire, ni formulaire de contact.",
        privacyDataTitle: "Données utilisées par le site",
        privacyData:
          "Le site enregistre le thème et le choix de confidentialité dans le stockage local de votre navigateur. La langue choisie figure dans l’URL de la page. Ces préférences ne sont pas envoyées à un serveur Matte. L’hébergeur peut traiter des données techniques de requête, comme l’adresse IP, pour fournir et sécuriser le site ; consultez sa politique de confidentialité pour connaître ses durées de conservation.",
        privacyThirdPartyTitle: "Services externes",
        privacyThirdParty:
          "Les liens vers GitHub et d’autres services ouvrent leurs propres sites, soumis à leurs politiques de confidentialité. Ce site n’intègre ni outil d’audience, ni pixel publicitaire, ni lecteur multimédia tiers.",
        privacyRightsTitle: "Vos choix",
        privacyRights:
          "Vous pouvez effacer à tout moment les données locales de ce site dans votre navigateur ; le thème choisi sera réinitialisé. Le site ne conserve aucun profil utilisateur.",
        privacyContactTitle: "Questions",
        privacyContact:
          "Pour une question ou une demande relative à la vie privée, écrivez à Matte. N’envoyez aucune donnée sensible dans une issue publique.",
        cookiesIntroTitle: "Données enregistrées",
        cookiesIntro:
          "Ce site ne dépose aucun cookie HTTP. Il enregistre le thème choisi dans le stockage local du navigateur ; la langue figure dans l’URL de la page.",
        cookiesStorageTitle: "Préférences locales",
        cookiesStorage:
          "Le thème est enregistré sous matte-theme dans le stockage local et reste dans ce navigateur jusqu’à l’effacement des données du site. Aucun consentement ni cookie facultatif n’est enregistré.",
        cookiesChoiceTitle: "Préférence de thème",
        cookiesChoice:
          "Il n’y a aucun cookie à accepter ou refuser. Effacez le stockage local de ce site pour supprimer le thème mémorisé.",
        cookiesThirdPartyTitle: "Cookies tiers",
        cookiesThirdParty:
          "Les liens externes peuvent utiliser des cookies après votre départ du site. Leurs éditeurs gèrent ces cookies et les décrivent dans leurs propres politiques.",
        policyLastUpdated: "Dernière révision : 18 décembre 2026.",
        legalOperatorTitle: "Éditeur du projet",
        legalOperator:
          "Matte est un projet open source maintenu par ses contributeurs. Le dépôt public et son gestionnaire d’issues sont hébergés sur github.com/RichardDorian/Matte. Ce site ne publie ni adresse postale ni personne morale distincte.",
        legalHostingTitle: "Hébergement",
        legalHosting:
          "Le site est une application statique. L’hébergeur et ses informations légales dépendent de la configuration de déploiement. Le dépôt du projet contient le code source du site.",
        legalCopyrightTitle: "Droits et licences",
        legalCopyright:
          "Le logiciel Matte est distribué sous licence GPL-3.0-or-later. Certains éléments du site peuvent avoir des mentions distinctes ; vérifiez les fichiers de licence du dépôt avant toute réutilisation.",
        legalContactTitle: "Contact",
        legalContact:
          "Pour une question sur le projet ou signaler une erreur, utilisez le gestionnaire d’issues public. Pour la vie privée ou la sécurité, écrivez à Matte.",
        termsScopeTitle: "Objet",
        termsScope:
          "Ce site présente Matte, un système d’exploitation open source expérimental. Les fonctions et la compatibilité matérielle évoluent ; consultez la documentation et les notes de version avant toute installation.",
        termsLicenseTitle: "Logiciel et contenus",
        termsLicense:
          "Le site ne modifie pas les licences de Matte et de ses composants. Les licences du logiciel figurent dans le dépôt. Vérifiez la licence applicable avant de réutiliser du code ou des médias.",
        termsAvailabilityTitle: "Disponibilité",
        termsAvailability:
          "Le site et les services liés sont fournis selon leur disponibilité. Les liens peuvent changer ou devenir inaccessibles ; le projet peut modifier ou retirer des informations sans préavis.",
        termsLiabilityTitle: "Utilisation à vos risques",
        termsLiability:
          "Matte est expérimental. Les images peuvent contenir des défauts et être incompatibles avec votre matériel. Lisez les consignes d’installation et sauvegardez vos données avant d’écrire une image sur un support.",
        termsChangesTitle: "Évolutions",
        termsChanges:
          "Ces conditions décrivent le site dans son état actuel. Elles peuvent évoluer avec le site ou le projet. La date de cette page indique sa dernière révision.",
        projectAboutKicker: "Voici Matte",
        projectAboutTitle: "Un petit système pour le grand écran.",
        projectAboutBody:
          "Matte transforme un PC ou un Raspberry Pi en boîtier TV. Basé sur Linux, il se pilote à la télécommande.",
        projectSourceLink: "Découvrir le projet",
        projectScreenshotAlt: "L’écran d’accueil de Matte",
        projectScreenshotCaption: "L’écran d’accueil avec des images de démonstration.",
        projectFeaturesKicker: "Dans Matte",
        projectFeaturesTitle: "Vos médias sur votre télé.",
        projectFeatureMediaTitle: "Fichiers et disques",
        projectFeatureMediaBody:
          "Regardez vos films et écoutez votre musique depuis un disque. Connectez Jellyfin pour retrouver votre bibliothèque.",
        projectFeatureLiveTitle: "Télévision en direct",
        projectFeatureLiveBody: "Parcourez les chaînes et regardez l’IPTV de votre fournisseur.",
        projectFeatureAppsTitle: "Plus d’applications",
        projectFeatureAppsBody: "Découvrez et installez des applications depuis l’App Store.",
        projectGetKicker: "Pour commencer",
        projectGetTitle: "Essayez Matte.",
        projectGetBody:
          "Matte est expérimental. Essayez-le dans une machine virtuelle ou découvrez les images disponibles pour votre matériel.",
        projectGetLink: "Voir les versions",
        lightMode: "Passer en mode clair",
        darkMode: "Passer en mode sombre",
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
        navFeatures: "Fonctions",
        navTry: "Essayer",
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
        featureGuide: "Explorar funciones",
        notFoundKicker: "Fuera del mapa",
        notFoundTitle: "Esta página se ha perdido.",
        notFoundBody:
          "Puede que la dirección haya cambiado o que la página ya no exista. Volvamos a Matte.",
        notFoundHome: "Volver al inicio",
        technicalDocs: "Documentación técnica",
        featureGuideKicker: "Pensado para el salón",
        featureGuideTitle: "Tus contenidos, en un solo lugar.",
        featureGuideIntro:
          "Matte convierte un PC pequeño o una Raspberry Pi en un dispositivo para la tele. Descubre qué puedes hacer y cómo funcionan sus partes.",
        featureExplore: "Explorar las funciones",
        featureHomeTitle: "Una pantalla para el sofá.",
        featureHomeBody:
          "Navega con un mando, teclado o controlador. La pantalla de inicio mantiene tus apps y contenidos recientes a un botón, con una interfaz legible desde el sofá.",
        featureHomeNote:
          "HDMI-CEC permite usar el mando de un televisor compatible. También funcionan mandos USB y Bluetooth.",
        featureHomeAlt: "Pantalla de inicio de Matte en la máquina virtual QEMU",
        featureHomeCaption: "Matte 0.3.1-beta.1 en ejecución en la máquina virtual QEMU.",
        featureAppsTitle: "Añade las apps que quieras.",
        featureAppsBody:
          "Files, Live TV, IPTV, discos, Settings y App Store vienen con Matte. Instala apps publicadas desde la tienda, como Jellyfin para tu servidor y Spotify a través de Encore.",
        featureAppsNote:
          "Las apps son proyectos independientes. Su disponibilidad y acceso dependen de cada una.",
        featureAppsAlt: "App Store de Matte abierta en la máquina virtual QEMU",
        featureAppsCaption: "La App Store de Matte 0.3.1-beta.1, capturada en QEMU.",
        featureFilesTitle: "Reproduce lo que ya tienes.",
        featureFilesBody:
          "Explora unidades USB e internas con Files. Ve películas, escucha música o abre un disco; conecta Jellyfin para reproducir tu biblioteca en red.",
        featureFilesNote:
          "Admite FAT32, exFAT, NTFS y ext4. El sistema monta las unidades en modo de solo lectura.",
        featureFilesAlt: "Files de Matte explora contenidos de una unidad en QEMU",
        featureFilesCaption:
          "Files explora una unidad multimedia en Matte 0.3.1-beta.1 sobre QEMU.",
        featurePlaybackTitle: "Un reproductor que sigue la película.",
        featurePlaybackBody:
          "Matte puede adaptar la frecuencia del televisor a la película y enviar HDR10 o HLG si la pantalla es compatible. Elige pistas de audio y subtítulos y continúa donde lo dejaste.",
        featurePlaybackNote:
          "La decodificación por hardware y la salida HDR dependen de la placa, el controlador gráfico, el televisor y el receptor.",
        featurePlaybackAlt: "Reproductor de vídeo de Matte en la máquina virtual QEMU",
        featurePlaybackCaption:
          "Vídeo de muestra en Matte 0.3.1-beta.1 sobre QEMU. La VM no demuestra la decodificación por hardware.",
        featureLiveTitle: "Televisión en directo con guía.",
        featureLiveBody:
          "Añade una lista IPTV y su guía de TV. Consulta lo que se emite, cambia de canal, pausa y retrocede dentro del búfer disponible.",
        featureLiveNote:
          "Matte lee listas M3U y guías XMLTV. Los canales dependen de tu proveedor.",
        featureLiveAlt: "Pantalla de configuración de una lista IPTV de Matte en QEMU",
        featureLiveCaption: "Añadir una lista IPTV en Matte 0.3.1-beta.1, capturado en QEMU.",
        featurePictureSoundTitle: "Imagen y sonido, a tu manera.",
        featurePictureSoundBody:
          "Elige el modo de pantalla, la frecuencia de imagen y el tone mapping HDR. Envía formatos surround compatibles por HDMI o elige una salida HDMI, analógica, USB o Bluetooth.",
        featurePictureSoundNote:
          "Los formatos dependen de la pantalla, el equipo de audio y la placa.",
        featurePictureSoundAlt: "Ajustes de pantalla de Matte en la máquina virtual QEMU",
        featurePictureSoundCaption:
          "Ajustes de pantalla de Matte 0.3.1-beta.1 en QEMU; las capacidades varían según el equipo.",
        featureDevicesTitle: "Conecta los dispositivos de tu televisor.",
        featureDevicesBody:
          "Usa Ethernet o Wi-Fi compatible, empareja mandos y dispositivos de audio Bluetooth, y deja que HDMI-CEC conecte Matte con el mando y el estado del televisor.",
        featureDevicesNote:
          "La compatibilidad inalámbrica y gráfica depende de la placa. Comprueba las notas antes de instalar.",
        featureDevicesAlt: "Ajustes de red y dispositivos de Matte en QEMU",
        featureDevicesCaption: "Ajustes de red de Matte 0.3.1-beta.1, capturados en QEMU.",
        featureMoreKicker: "Aún experimental",
        featureMoreTitle: "Comprueba tu hardware.",
        featureMoreBody:
          "Matte sigue en desarrollo. La compatibilidad cambia según la placa y algunas funciones requieren un televisor, receptor o GPU compatible. La documentación del proyecto recoge los requisitos y límites actuales.",
        footerDevelopers: "Desarrollo",
        contributingGuide: "Guía completa para contribuir",
        guideArchitecture: "Arquitectura del sistema",
        guideApps: "Introducción al desarrollo de apps",
        guideAppStart: "Inicio rápido del SDK",
        guideAppBuild: "Compilación y requisitos de apps",
        guideAppPackage: "Empaquetar y publicar apps",
        guideAppApi: "Referencia de las API del sistema",
        guideLiveTv: "Televisión en directo y proveedores",
        guideDebugBridge: "Puente de depuración para desarrollo",
        guidePolicies: "Políticas de hardware y sistema",
        guideDecisions: "Decisiones de arquitectura",
        policyKicker: "Información del sitio",
        privacyIntroTitle: "Quién mantiene el sitio",
        privacyIntro:
          "Matte es un proyecto de software de código abierto. Este sitio presenta el proyecto y enlaza su código fuente y versiones. No tiene cuentas, comentarios ni formularios de contacto.",
        privacyDataTitle: "Datos que utiliza el sitio",
        privacyData:
          "El sitio guarda el tema y la elección de privacidad en el almacenamiento local del navegador. El idioma seleccionado forma parte de la URL. Estas preferencias no se envían a un servidor de Matte. El proveedor de alojamiento puede procesar datos técnicos de las solicitudes, como la dirección IP, para servir y proteger el sitio; consulta su aviso de privacidad para conocer la conservación de datos.",
        privacyThirdPartyTitle: "Servicios externos",
        privacyThirdParty:
          "Los enlaces a GitHub y otros servicios abren sus propias páginas y políticas de privacidad. Este sitio no integra analítica, píxeles publicitarios ni reproductores multimedia de terceros.",
        privacyRightsTitle: "Tus opciones",
        privacyRights:
          "Puedes borrar los datos locales de este sitio desde el navegador; esto también restablece el tema elegido. El sitio no mantiene perfiles de usuario.",
        privacyContactTitle: "Consultas",
        privacyContact:
          "Para consultas o solicitudes de privacidad, escribe a Matte. No envíes información sensible en una incidencia pública.",
        cookiesIntroTitle: "Datos guardados",
        cookiesIntro:
          "Este sitio no instala cookies HTTP. Guarda el tema elegido en el almacenamiento local del navegador; el idioma forma parte de la URL.",
        cookiesStorageTitle: "Preferencias locales",
        cookiesStorage:
          "El tema se guarda como matte-theme en el almacenamiento local y permanece en este navegador hasta que se borren los datos del sitio. No se guarda consentimiento ni ninguna cookie opcional.",
        cookiesChoiceTitle: "Preferencia de tema",
        cookiesChoice:
          "No hay cookies que aceptar o rechazar. Borra el almacenamiento local de este sitio para eliminar el tema guardado.",
        cookiesThirdPartyTitle: "Cookies de terceros",
        cookiesThirdParty:
          "Los enlaces externos pueden usar cookies después de salir de este sitio. Sus operadores las controlan y explican en sus propias políticas.",
        policyLastUpdated: "Última revisión: 18 de diciembre de 2026.",
        legalOperatorTitle: "Responsable del proyecto",
        legalOperator:
          "Matte es un proyecto de código abierto mantenido por sus colaboradores. El repositorio público y su gestor de incidencias están en github.com/RichardDorian/Matte. Este sitio no publica una dirección postal ni una entidad legal independiente.",
        legalHostingTitle: "Alojamiento",
        legalHosting:
          "El sitio web es una aplicación estática. El proveedor de alojamiento y sus datos legales dependen de la configuración de despliegue. El repositorio del proyecto contiene el código del sitio.",
        legalCopyrightTitle: "Derechos y licencias",
        legalCopyright:
          "Matte se distribuye bajo GPL-3.0-or-later. Algunos recursos del sitio pueden tener avisos distintos; consulta los archivos de licencia del repositorio antes de reutilizarlos.",
        legalContactTitle: "Contacto",
        legalContact:
          "Para consultas o correcciones del proyecto, usa el gestor público de incidencias. Para privacidad y seguridad, escribe a Matte.",
        termsScopeTitle: "Ámbito",
        termsScope:
          "Este sitio informa sobre Matte, un sistema operativo experimental y de código abierto. Las funciones y el hardware compatible pueden cambiar; consulta la documentación y las notas de versión antes de instalarlo.",
        termsLicenseTitle: "Software y contenidos",
        termsLicense:
          "El sitio no cambia las licencias de Matte ni de sus componentes. Las licencias del software están en el repositorio. Comprueba la licencia correspondiente antes de copiar código o contenido multimedia.",
        termsAvailabilityTitle: "Disponibilidad",
        termsAvailability:
          "El sitio y los servicios enlazados se ofrecen según su disponibilidad. Los enlaces pueden cambiar o dejar de funcionar, y el proyecto puede modificar o retirar información sin previo aviso.",
        termsLiabilityTitle: "Uso bajo tu responsabilidad",
        termsLiability:
          "Matte es experimental. Las imágenes pueden tener defectos y no ser compatibles con tu hardware. Lee las instrucciones de instalación y haz una copia de seguridad antes de escribir una imagen en un dispositivo.",
        termsChangesTitle: "Cambios",
        termsChanges:
          "Estas condiciones describen el sitio actual y pueden cambiar junto con el sitio o el proyecto. La fecha de esta página indica su última revisión.",
        projectAboutKicker: "Conoce Matte",
        projectAboutTitle: "Un pequeño sistema para la pantalla grande.",
        projectAboutBody:
          "Matte convierte un PC o Raspberry Pi en un dispositivo para la tele. Usa Linux y se maneja con un mando.",
        projectSourceLink: "Explorar el proyecto",
        projectScreenshotAlt: "La pantalla de inicio de Matte",
        projectScreenshotCaption: "La pantalla de inicio con imágenes de demostración.",
        projectFeaturesKicker: "Dentro de Matte",
        projectFeaturesTitle: "Tus contenidos en tu tele.",
        projectFeatureMediaTitle: "Archivos y discos",
        projectFeatureMediaBody:
          "Ve películas o escucha música desde un disco. Conecta Jellyfin para acceder a tu biblioteca.",
        projectFeatureLiveTitle: "Televisión en directo",
        projectFeatureLiveBody: "Explora canales y mira la IPTV de tu proveedor.",
        projectFeatureAppsTitle: "Más aplicaciones",
        projectFeatureAppsBody: "Descubre e instala aplicaciones desde la App Store.",
        projectGetKicker: "Para empezar",
        projectGetTitle: "Prueba Matte.",
        projectGetBody:
          "Matte es experimental. Pruébalo en una máquina virtual o consulta las imágenes disponibles para tu equipo.",
        projectGetLink: "Ver versiones",
        lightMode: "Activar modo claro",
        darkMode: "Activar modo oscuro",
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
        navFeatures: "Funciones",
        navTry: "Probar",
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
