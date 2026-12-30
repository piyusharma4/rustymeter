//! The interface's words. English is the key, as in rustyfiles' own `t!`: what a table lacks is shown in English.
//!
//! A `{}` stands for a number or a name and is in every translation too; the tests look after that.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    De,
    Es,
    Fr,
    Hi,
    Tr,
}

impl Lang {
    /// Each with its code and its own name.
    pub const ALL: [(Lang, &str, &str); 6] =
        [(Lang::En, "en", "English"), (Lang::De, "de", "Deutsch"), (Lang::Es, "es", "Español"), (Lang::Fr, "fr", "Français"), (Lang::Hi, "hi", "हिन्दी"), (Lang::Tr, "tr", "Türkçe")];

    /// `de` and `de-AT` are German. A language without a table is English.
    pub fn of(code: &str) -> Lang {
        let short = code.split(['-', '_']).next().unwrap_or_default().to_lowercase();
        Self::ALL.iter().find(|l| l.1 == short).map_or(Lang::En, |l| l.0)
    }

    pub fn t(self, english: &'static str) -> &'static str {
        let column = match self {
            Lang::En => return english,
            Lang::De => 0,
            Lang::Es => 1,
            Lang::Fr => 2,
            Lang::Hi => 3,
            Lang::Tr => 4,
        };
        WORDS.iter().find(|w| w.0 == english).map_or(english, |w| w.1[column])
    }

    /// The text with `value` in the place of its `{}`.
    pub fn with(self, english: &'static str, value: &str) -> String {
        self.t(english).replacen("{}", value, 1)
    }

    /// `Wed`.
    pub fn weekday(self, d: chrono::NaiveDate) -> &'static str {
        self.names().0.split(' ').nth(chrono::Datelike::weekday(&d).num_days_from_monday() as usize).unwrap_or_default()
    }

    /// The days from Monday on and the months, short.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Lang::En => ("Mon Tue Wed Thu Fri Sat Sun", "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"),
            Lang::De => ("Mo Di Mi Do Fr Sa So", "Jan. Feb. März Apr. Mai Juni Juli Aug. Sept. Okt. Nov. Dez."),
            Lang::Es => ("lun mar mié jue vie sáb dom", "ene feb mar abr may jun jul ago sept oct nov dic"),
            Lang::Fr => ("lun. mar. mer. jeu. ven. sam. dim.", "janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc."),
            Lang::Hi => ("सोम मंगल बुध गुरु शुक्र शनि रवि", "जन॰ फ़र॰ मार्च अप्रैल मई जून जुल॰ अग॰ सित॰ अक्टू॰ नव॰ दिस॰"),
            Lang::Tr => ("Pzt Sal Çar Per Cum Cmt Paz", "Oca Şub Mar Nis May Haz Tem Ağu Eyl Eki Kas Ara"),
        }
    }

    /// `Wed 30 Dec`.
    pub fn day(self, d: chrono::NaiveDate) -> String {
        use chrono::Datelike;
        let (week, month) = (self.weekday(d), self.names().1.split(' ').nth(d.month0() as usize).unwrap_or_default());
        match self {
            Lang::De => format!("{week}, {}. {month}", d.day()),
            Lang::Tr => format!("{} {month} {week}", d.day()),
            _ => format!("{week} {} {month}", d.day()),
        }
    }
}

type Words = &'static [(&'static str, [&'static str; 5])];

#[rustfmt::skip]
pub const WORDS: Words = &[
    // The tabs
    ("Usage", ["Nutzung", "Uso", "Usage", "उपयोग", "Kullanım"]),
    ("Accounts", ["Konten", "Cuentas", "Comptes", "खाते", "Hesaplar"]),
    ("Quick access", ["Schnellzugriff", "Acceso rápido", "Accès rapide", "त्वरित पहुँच", "Hızlı erişim"]),
    ("Settings", ["Einstellungen", "Configuración", "Paramètres", "सेटिंग्स", "Ayarlar"]),
    // The capsule
    ("AI today", ["KI heute", "IA hoy", "IA ce jour", "आज AI", "Bugün YZ"]),
    ("tokens today", ["Tokens heute", "tokens hoy", "jetons ce jour", "आज के टोकन", "bugün token"]),
    ("no limit yet", ["noch kein Limit", "sin límite aún", "pas de limite", "सीमा नहीं", "limit yok"]),
    // Usage
    ("Today", ["Heute", "Hoy", "Aujourd'hui", "आज", "Bugün"]),
    ("7 days", ["7 Tage", "7 días", "7 jours", "7 दिन", "7 gün"]),
    ("30 days", ["30 Tage", "30 días", "30 jours", "30 दिन", "30 gün"]),
    ("Projects", ["Projekte", "Proyectos", "Projets", "प्रोजेक्ट", "Projeler"]),
    ("Models", ["Modelle", "Modelos", "Modèles", "मॉडल", "Modeller"]),
    ("Tools", ["Tools", "Herramientas", "Outils", "टूल", "Araçlar"]),
    ("And for {}", ["Und nach {}", "Y también {}", "Ainsi que {}", "और {} के लिए", "Ayrıca {}"]),
    ("Days", ["Tage", "Días", "Jours", "दिन", "Günler"]),
    ("{} tokens", ["{} Tokens", "{} tokens", "{} jetons", "{} टोकन", "{} token"]),
    ("usual day {}", ["üblicher Tag {}", "día normal {}", "jour habituel {}", "आम दिन {}", "olağan gün {}"]),
    ("no price", ["kein Preis", "sin precio", "sans prix", "कीमत नहीं", "fiyat yok"]),
    ("Reading the logs...", ["Protokolle werden gelesen...", "Leyendo los registros...", "Lecture des journaux...", "लॉग पढ़े जा रहे हैं...", "Günlükler okunuyor..."]),
    ("No AI coding in this time", ["In dieser Zeit kein KI-Coding", "Sin programación con IA en este periodo", "Pas de code avec l'IA sur cette période", "इस समय में कोई AI कोडिंग नहीं", "Bu sürede YZ ile kodlama yok"]),
    ("Last used: {}", ["Zuletzt benutzt: {}", "Último uso: {}", "Dernière utilisation : {}", "पिछला उपयोग: {}", "Son kullanım: {}"]),
    ("No logs found on this PC", ["Keine Protokolle auf diesem PC", "No hay registros en este PC", "Aucun journal sur ce PC", "इस PC पर कोई लॉग नहीं मिला", "Bu bilgisayarda günlük yok"]),
    ("Looked in:", ["Gesucht in:", "Se buscó en:", "Dossiers vérifiés :", "यहाँ देखा:", "Bakılan yerler:"]),
    ("Chats in the Claude and ChatGPT apps or on the web leave no log here, so they have no cost here. Claude chats do count in the plan limits on the Accounts tab.",
        ["Chats in den Apps von Claude und ChatGPT oder im Web hinterlassen hier kein Protokoll und haben hier keine Kosten. Claude-Chats zählen aber bei den Limits im Tab Konten.",
         "Los chats en las apps de Claude y ChatGPT o en la web no dejan registro aquí, así que no tienen coste aquí. Los de Claude sí cuentan en los límites de la pestaña Cuentas.",
         "Les discussions dans les applis Claude et ChatGPT ou sur le web ne laissent pas de journal ici, donc pas de coût. Celles de Claude comptent dans les limites de l'onglet Comptes.",
         "Claude और ChatGPT ऐप या वेब की चैट यहाँ कोई लॉग नहीं छोड़तीं, इसलिए यहाँ उनकी लागत नहीं है। Claude की चैट खाते टैब की सीमाओं में गिनी जाती हैं।",
         "Claude ve ChatGPT uygulamalarındaki ya da web'deki sohbetler burada günlük bırakmaz, bu yüzden burada maliyetleri yoktur. Claude sohbetleri Hesaplar sekmesindeki limitlere sayılır."]),
    ("{} more below", ["{} weitere darunter", "{} más abajo", "{} de plus en dessous", "नीचे {} और", "aşağıda {} tane daha"]),
    ("An estimate at API prices, not your bill.", ["Schätzung zu API-Preisen, nicht Ihre Rechnung.", "Estimación a precios de API, no tu factura.", "Estimation aux prix de l'API, pas votre facture.", "API कीमतों पर अनुमान, आपका बिल नहीं।", "API fiyatlarıyla tahmin, faturanız değil."]),
    ("Prices of {}. Read from logs on this PC only.", ["Preise vom {}. Nur aus Protokollen dieses PCs.", "Precios del {}. Solo de registros de este PC.", "Prix du {}. Lus dans les journaux de ce PC.", "{} की कीमतें। केवल इस PC के लॉग से।", "{} fiyatları. Yalnızca bu bilgisayarın günlükleri."]),
    ("Your prices.json has a mistake, so it is not used.", ["Ihre prices.json hat einen Fehler und wird nicht benutzt.", "Tu prices.json tiene un error y no se usa.", "Votre prices.json contient une erreur et n'est pas utilisé.", "आपकी prices.json में गलती है, इसलिए उसका उपयोग नहीं हो रहा।", "prices.json dosyanızda hata var, kullanılmıyor."]),
    ("+ means some tokens are of a model without a known price.", ["+ heißt: Für manche Tokens ist kein Preis bekannt.", "+ indica tokens de un modelo sin precio conocido.", "+ : certains jetons viennent d'un modèle sans prix connu.", "+ का मतलब: कुछ टोकन के मॉडल की कीमत पता नहीं।", "+ : bazı token'ların modelinin fiyatı bilinmiyor."]),
    // No room in the Dock
    ("No room in the Dock. Make some?", ["Kein Platz im Dock. Platz schaffen?", "No hay sitio en el Dock. ¿Hacer sitio?", "Plus de place dans le Dock. En faire ?", "Dock में जगह नहीं। जगह बनाएँ?", "Dock'ta yer yok. Yer açılsın mı?"]),
    ("The Dock has no room for the meter", ["Im Dock ist kein Platz für den Zähler", "El Dock no tiene sitio para el medidor", "Le Dock n'a pas de place pour le compteur", "Dock में मीटर के लिए जगह नहीं है", "Dock'ta sayaç için yer yok"]),
    ("It waits in the tray until there is room. To make some, open rustyfiles, Settings, Dock, and change one of these:",
        ["Er wartet im Infobereich, bis Platz ist. Dafür in rustyfiles unter Einstellungen, Dock eines davon ändern:",
         "Espera en la bandeja hasta que haya sitio. Para hacerlo, abre rustyfiles, Configuración, Dock y cambia algo de esto:",
         "Il attend dans la zone de notification. Pour faire de la place, ouvrez rustyfiles, Paramètres, Dock et changez l'un de ces points :",
         "जगह मिलने तक यह ट्रे में रहता है। जगह बनाने के लिए rustyfiles की सेटिंग्स में Dock खोलें और इनमें से कुछ बदलें:",
         "Yer açılana kadar tepside bekler. Yer açmak için rustyfiles'ta Ayarlar, Dock'u açın ve bunlardan birini değiştirin:"]),
    ("Dock size: a little smaller", ["Dock-Größe: etwas kleiner", "Tamaño del Dock: algo menor", "Taille du Dock : un peu plus petite", "Dock का आकार: थोड़ा छोटा", "Dock boyutu: biraz daha küçük"]),
    ("Space between icons: less", ["Abstand zwischen Symbolen: kleiner", "Espacio entre iconos: menos", "Espace entre les icônes : moins", "आइकन के बीच जगह: कम", "Simgeler arasındaki boşluk: daha az"]),
    ("Hide the Recycle Bin, Hide Downloads: on", ["Papierkorb ausblenden, Downloads ausblenden: ein", "Ocultar la Papelera de reciclaje, Ocultar Descargas: sí", "Masquer la Corbeille, Masquer Téléchargements : oui", "रीसायकल बिन छिपाएँ, डाउनलोड छिपाएँ: चालू", "Geri Dönüşüm Kutusu'nu gizle, İndirilenler'i gizle: açık"]),
    ("Every tray icon on the island: off", ["Jedes Infobereichssymbol auf der Insel: aus", "Todos los iconos de la bandeja en la isla: no", "Toutes les icônes de la zone de notification sur l'île : non", "द्वीप पर हर सिस्टम ट्रे आइकन: बंद", "Tüm tepsi simgeleri adada: kapalı"]),
    ("Or unpin an app you seldom use.", ["Oder eine selten benutzte App lösen.", "O desancla una app que uses poco.", "Ou détachez une appli peu utilisée.", "या कम इस्तेमाल वाला ऐप अनपिन करें।", "Ya da az kullandığınız bir uygulamanın sabitlemesini kaldırın."]),
    ("Show it above the Dock instead", ["Stattdessen über dem Dock zeigen", "Mostrarlo encima del Dock", "L'afficher au-dessus du Dock", "इसके बजाय Dock के ऊपर दिखाएँ", "Bunun yerine Dock'un üstünde göster"]),
    // Accounts
    ("Your real plan limits. Each tool signs you in itself, so rustymeter never sees a password.",
        ["Ihre echten Plan-Limits. rustymeter sieht nie ein Passwort: Jedes Tool meldet Sie selbst an, im eigenen Fenster.",
         "Los límites reales de tu plan. rustymeter nunca ve una contraseña: cada herramienta inicia tu sesión en su propia ventana.",
         "Les vraies limites de votre forfait. rustymeter ne voit jamais de mot de passe : chaque outil vous connecte dans sa propre fenêtre.",
         "अपने प्लान की असली सीमाएँ देखें। rustymeter कभी पासवर्ड नहीं देखता: हर टूल अपनी ही विंडो में साइन इन कराता है।",
         "Planınızın gerçek limitlerini görün. rustymeter parolanızı hiç görmez: her araç oturumu kendi penceresinde açar."]),
    ("Looking...", ["Wird geprüft...", "Comprobando...", "Vérification...", "देखा जा रहा है...", "Bakılıyor..."]),
    ("{} is not on this PC. It signs you in and knows your limits.", ["{} ist nicht auf diesem PC. Es meldet Sie an und kennt Ihre Limits.", "{} no está en este PC. Inicia tu sesión y conoce tus límites.", "{} n'est pas sur ce PC. Il vous connecte et connaît vos limites.", "{} इस PC पर नहीं है। वही साइन इन कराता है और आपकी सीमाएँ जानता है।", "{} bu bilgisayarda yok. Oturumunuzu o açar ve limitlerinizi bilir."]),
    ("{} does the sign-in and is not on this PC yet. One click installs it, and then your browser opens.",
        ["{} übernimmt die Anmeldung und ist noch nicht auf diesem PC. Ein Klick installiert es, dann öffnet sich Ihr Browser.",
         "{} inicia tu sesión y aún no está en este PC. Un clic lo instala y luego se abre tu navegador.",
         "{} gère la connexion et n'est pas encore sur ce PC. Un clic l'installe, puis votre navigateur s'ouvre.",
         "{} साइन इन कराता है और अभी इस PC पर नहीं है। एक क्लिक से वह इंस्टॉल होगा, फिर आपका ब्राउज़र खुलेगा।",
         "Oturumu {} açar ve henüz bu bilgisayarda yok. Tek tıklama onu kurar, sonra tarayıcınız açılır."]),
    ("{} was not installed. Try again, or get it from its website.", ["{} wurde nicht installiert. Nochmal versuchen oder von der Website holen.", "{} no se instaló. Reinténtalo u obténlo en su sitio web.", "{} n'a pas été installé. Réessayez ou prenez-le sur son site.", "{} इंस्टॉल नहीं हुआ। फिर कोशिश करें या उसकी वेबसाइट से लें।", "{} kurulmadı. Yeniden deneyin ya da web sitesinden alın."]),
    ("{} is being installed in the window that opened. The sign-in comes next.", ["{} wird im geöffneten Fenster installiert. Danach kommt die Anmeldung.", "{} se está instalando en la ventana abierta. Después viene el inicio de sesión.", "{} s'installe dans la fenêtre ouverte. La connexion vient ensuite.", "{} खुली विंडो में इंस्टॉल हो रहा है। इसके बाद साइन इन होगा।", "{} açılan pencerede kuruluyor. Sırada oturum açma var."]),
    ("Install and sign in", ["Installieren und anmelden", "Instalar e iniciar sesión", "Installer et se connecter", "इंस्टॉल करके साइन इन करें", "Kur ve oturum aç"]),
    ("Website", ["Website", "Sitio web", "Site web", "वेबसाइट", "Web sitesi"]),
    ("Get {}", ["{} holen", "Obtener {}", "Obtenir {}", "{} पाएँ", "{} edinin"]),
    ("Not signed in. {} opens a window, and then your browser.", ["Nicht angemeldet. Es öffnet sich ein Fenster von {} und dann Ihr Browser.", "Sin sesión. Se abre una ventana de {} y luego tu navegador.", "Non connecté. Une fenêtre de {} s'ouvre, puis votre navigateur.", "साइन इन नहीं है। {} की विंडो खुलेगी, फिर आपका ब्राउज़र।", "Oturum açık değil. Önce {} penceresi, sonra tarayıcınız açılır."]),
    ("Sign in", ["Anmelden", "Iniciar sesión", "Se connecter", "साइन इन करें", "Oturum aç"]),
    ("Finish the sign-in in the window that opened.", ["Schließen Sie die Anmeldung im geöffneten Fenster ab.", "Termina de iniciar sesión en la ventana abierta.", "Terminez la connexion dans la fenêtre ouverte.", "खुली विंडो में साइन इन पूरा करें।", "Açılan pencerede oturum açmayı tamamlayın."]),
    ("Signed in with an API key, which has no plan limits. Its cost is on the Usage tab.", ["Mit API-Schlüssel angemeldet, ohne Plan-Limits. Die Kosten stehen im Tab Nutzung.", "Sesión con clave de API, sin límites de plan. El coste está en la pestaña Uso.", "Connecté avec une clé d'API, sans limites de forfait. Le coût est dans l'onglet Usage.", "API कुंजी से साइन इन, जिसमें प्लान सीमा नहीं होती। लागत उपयोग टैब में है।", "API anahtarıyla oturum açık, plan limiti yok. Maliyeti Kullanım sekmesinde."]),
    ("Signed in. {} can ask for your limits every 5 minutes. It goes online for that and uses no tokens.", ["Angemeldet. {} kann alle 5 Minuten Ihre Limits abfragen. Dafür geht es online und verbraucht keine Tokens.", "Sesión iniciada. {} puede pedir tus límites cada 5 minutos. Se conecta para ello y no gasta tokens.", "Connecté. {} peut demander vos limites toutes les 5 minutes. Il va en ligne pour cela, sans consommer de jetons.", "साइन इन है। {} हर 5 मिनट में आपकी सीमाएँ पूछ सकता है। इसके लिए वह ऑनलाइन जाता है और टोकन खर्च नहीं करता।", "Oturum açık. {} limitlerinizi 5 dakikada bir sorabilir. Bunun için internete bağlanır, token harcamaz."]),
    ("Show my limits", ["Limits zeigen", "Ver mis límites", "Voir mes limites", "मेरी सीमाएँ दिखाएँ", "Limitlerimi göster"]),
    ("{} gave no limits. An update of it can help.", ["{} hat keine Limits genannt. Ein Update kann helfen.", "{} no dio límites. Actualizarlo puede ayudar.", "{} n'a pas donné de limites. Une mise à jour peut aider.", "{} ने सीमाएँ नहीं दीं। उसे अपडेट करने से मदद मिल सकती है।", "{} limit bildirmedi. Güncellemek işe yarayabilir."]),
    ("Try again", ["Nochmal", "Reintentar", "Réessayer", "फिर कोशिश करें", "Yeniden dene"]),
    ("{} hours", ["{} Stunden", "{} horas", "{} heures", "{} घंटे", "{} saat"]),
    ("Week", ["Woche", "Semana", "Semaine", "सप्ताह", "Hafta"]),
    ("{} days", ["{} Tage", "{} días", "{} jours", "{} दिन", "{} gün"]),
    ("starts again {}", ["beginnt neu {}", "se reinicia {}", "repart {}", "{} फिर शुरू", "yenilenir: {}"]),
    ("as of {}", ["Stand {}", "a las {}", "à {}", "{} तक", "{} itibarıyla"]),
    ("Live", ["Live", "En vivo", "En direct", "लाइव", "Canlı"]),
    // Quick access
    ("Claude usage", ["Claude-Nutzung", "Uso de Claude", "Usage Claude", "Claude उपयोग", "Claude kullanımı"]),
    ("ChatGPT usage", ["ChatGPT-Nutzung", "Uso de ChatGPT", "Usage ChatGPT", "ChatGPT उपयोग", "ChatGPT kullanımı"]),
    ("Add", ["Neu", "Añadir", "Ajouter", "जोड़ें", "Ekle"]),
    ("Recent projects", ["Letzte Projekte", "Proyectos recientes", "Projets récents", "हाल के प्रोजेक्ट", "Son projeler"]),
    ("Folders you work in with an AI tool come here.", ["Hier stehen Ordner, in denen Sie mit einem KI-Tool arbeiten.", "Aquí aparecen las carpetas donde trabajas con una herramienta de IA.", "Les dossiers où vous travaillez avec un outil d'IA arrivent ici.", "जिन फ़ोल्डरों में आप AI टूल से काम करते हैं, वे यहाँ आते हैं।", "Yapay zekâ aracıyla çalıştığınız klasörler buraya gelir."]),
    ("Or drop a file or folder on the capsule.", ["Oder eine Datei oder einen Ordner auf die Kapsel ziehen.", "O suelta un archivo o carpeta en la cápsula.", "Ou déposez un fichier ou dossier sur la capsule.", "या कोई फ़ाइल या फ़ोल्डर कैप्सूल पर छोड़ें।", "Ya da kapsülün üstüne dosya veya klasör bırakın."]),
    ("File or program...", ["Datei oder Programm...", "Archivo o programa...", "Fichier ou programme...", "फ़ाइल या प्रोग्राम...", "Dosya ya da program..."]),
    ("Folder...", ["Ordner...", "Carpeta...", "Dossier...", "फ़ोल्डर...", "Klasör..."]),
    ("Copied https link", ["Kopierter https-Link", "Enlace https copiado", "Lien https copié", "कॉपी किया https लिंक", "Kopyalanan https bağlantısı"]),
    ("Remove", ["Entfernen", "Quitar", "Retirer", "हटाएँ", "Kaldır"]),
    ("Move to the front", ["Nach vorn", "Mover al principio", "Mettre en premier", "सबसे आगे ले जाएँ", "En başa taşı"]),
    // Settings
    ("Capsule shows", ["Kapsel zeigt", "La cápsula muestra", "La capsule montre", "कैप्सूल दिखाए", "Kapsül göstersin"]),
    ("Cost today", ["Kosten heute", "Coste de hoy", "Coût du jour", "आज की लागत", "Bugünkü maliyet"]),
    ("Plan limit", ["Plan-Limit", "Límite del plan", "Limite du forfait", "प्लान सीमा", "Plan limiti"]),
    ("Tokens today", ["Tokens heute", "Tokens de hoy", "Jetons du jour", "आज के टोकन", "Bugünkü token"]),
    ("Place in the Dock", ["Platz im Dock", "Lugar en el Dock", "Place dans le Dock", "Dock में जगह", "Dock'taki yeri"]),
    ("Where there is room", ["Wo Platz ist", "Donde haya sitio", "Où il y a de la place", "जहाँ जगह हो", "Yer olan yerde"]),
    ("By the clock", ["Bei der Uhr", "Junto al reloj", "Près de l'horloge", "घड़ी के पास", "Saatin yanında"]),
    ("By Start", ["Bei Start", "Junto a Inicio", "Près de Démarrer", "स्टार्ट के पास", "Başlat'ın yanında"]),
    ("Always small", ["Immer klein", "Siempre pequeña", "Toujours petite", "हमेशा छोटा", "Hep küçük"]),
    ("When the Dock is full", ["Wenn das Dock voll ist", "Si el Dock está lleno", "Si le Dock est plein", "Dock भरा हो तो", "Dock doluysa"]),
    ("Wait in the tray", ["Im Infobereich warten", "Esperar en la bandeja", "Attendre dans la zone", "ट्रे में रहे", "Tepside beklesin"]),
    ("Go above the Dock", ["Über das Dock", "Ir encima del Dock", "Au-dessus du Dock", "Dock के ऊपर जाए", "Dock'un üstüne çıksın"]),
    ("Daily budget", ["Tagesbudget", "Presupuesto diario", "Budget du jour", "दिन का बजट", "Günlük bütçe"]),
    ("Off", ["Aus", "No", "Non", "बंद", "Kapalı"]),
    ("Open with Ctrl+Alt+U", ["Öffnen mit Strg+Alt+U", "Abrir con Ctrl+Alt+U", "Ouvrir avec Ctrl+Alt+U", "Ctrl+Alt+U से खोलें", "Ctrl+Alt+U ile aç"]),
    ("Another program uses Ctrl+Alt+U", ["Strg+Alt+U ist schon belegt", "Otro programa usa Ctrl+Alt+U", "Ctrl+Alt+U est déjà pris", "Ctrl+Alt+U कोई और प्रोग्राम ले चुका है", "Ctrl+Alt+U başka programda"]),
    ("Start with Windows", ["Mit Windows starten", "Iniciar con Windows", "Démarrer avec Windows", "Windows के साथ शुरू हो", "Windows ile başlat"]),
    ("Language", ["Sprache", "Idioma", "Langue", "भाषा", "Dil"]),
    ("As in rustyfiles", ["Wie in rustyfiles", "Como en rustyfiles", "Comme rustyfiles", "rustyfiles जैसी", "rustyfiles'taki gibi"]),
    // The menu
    ("Open", ["Öffnen", "Abrir", "Ouvrir", "खोलें", "Aç"]),
    ("Refresh now", ["Jetzt aktualisieren", "Actualizar ahora", "Actualiser", "अभी ताज़ा करें", "Şimdi yenile"]),
    ("Copy today's numbers", ["Heutige Zahlen kopieren", "Copiar las cifras de hoy", "Copier les chiffres du jour", "आज के आँकड़े कॉपी करें", "Bugünün rakamlarını kopyala"]),
    ("Quit rustymeter", ["rustymeter beenden", "Salir de rustymeter", "Quitter rustymeter", "rustymeter बंद करें", "rustymeter'dan çık"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_translation_is_there_and_keeps_its_place_for_a_value() {
        for (english, all) in WORDS {
            for text in all {
                assert!(!text.trim().is_empty(), "{english}");
                assert_eq!(text.matches("{}").count(), english.matches("{}").count(), "{text}");
            }
        }
        let mut seen = std::collections::HashSet::new();
        assert!(WORDS.iter().all(|w| seen.insert(w.0)), "a text stands twice");
    }

    /// Reads the add-on's source: each text given to `t("...")` or `with("...")` has its line in the table.
    #[test]
    fn every_text_of_the_interface_is_in_the_table() {
        let mut files = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app"))];
        let mut found = 0;
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for call in [".t(\"", ".with(\"", "tr!(\""] {
                for (at, _) in source.match_indices(call) {
                    let text = &source[at + call.len()..];
                    let text = &text[..text.find('"').unwrap()];
                    assert!(WORDS.iter().any(|w| w.0 == text), "{}: {text:?} has no translations", path.display());
                    found += 1;
                }
            }
        }
        assert!(found > 40, "{found}");
    }

    #[test]
    fn a_language_is_found_by_its_code() {
        assert_eq!((Lang::of("de-AT"), Lang::of("TR"), Lang::of("pl"), Lang::of("")), (Lang::De, Lang::Tr, Lang::En, Lang::En));
        assert_eq!(Lang::De.with("{} hours", "5"), "5 Stunden");
        assert_eq!(Lang::De.t("not in the table"), "not in the table");
    }

    #[test]
    fn days_read_as_people_write_them() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        assert_eq!(Lang::ALL.map(|l| l.0.day(d)), ["Wed 30 Dec", "Mi, 30. Dez.", "mié 30 dic", "mer. 30 déc.", "बुध 30 दिस॰", "30 Ara Çar"]);
    }
}
